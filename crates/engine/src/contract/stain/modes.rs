//! A map's modes: the maps that declare `@mode` ([`names`]), one of which a map node holds at a time. The node keeps
//! the settings of every mode it has held ([`Mode`]), so a mode comes back as it was left; and an edit that changes
//! what arrives at a map whose mode does not take it switches the node to the mode it last held that does, or to the
//! first ([`StainGraph::follow`]).
//!
//! Only a shipped mode is switched: a custom, pinned or empty map, and a map that reads its field off the sample, stay
//! as they are, whatever is wired in.

use std::collections::BTreeMap;

use render::assemble::declare::Accepts;
use render::assemble::{self, PortType, Shape};
use render::registry;
use serde::{Deserialize, Serialize};

use crate::contract::stain::graph::{GraphError, Node, NodeId, NodeKind, Occupant, StainGraph};
use crate::contract::stain::ports::Subtype;

/// The modes, by the map's name, in the order the first that takes a type is looked for.
pub fn names() -> Result<Vec<&'static str>, GraphError> {
    Ok(registry::modes()
        .map_err(|e| GraphError(e.to_string()))?
        .into_iter()
        .map(registry::Entry::name)
        .collect())
}

/// A mode a node held and the settings it had.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mode {
    pub name: String,
    pub params: BTreeMap<String, Vec<f64>>,
}

/// The mode named `name`, where a map of that name is one.
pub fn mode(name: &str) -> Option<&'static str> {
    let entry = registry::named(assemble::Kind::Map, name).ok()?;
    entry.mode().ok()?.map(|_| entry.name())
}

/// The mode `n` holds, where it is one.
pub fn mode_of(n: &Node) -> Option<&'static str> {
    match &n.occupant {
        Occupant::Named(name) if n.kind == NodeKind::Map => mode(name),
        _ => None,
    }
}

/// What arrives at an in-port, as the modes tell it apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arriving {
    /// A field of a subtype, or a value.
    Field(Accepts),
    Colour,
}

impl From<Subtype> for Accepts {
    fn from(s: Subtype) -> Accepts {
        match s {
            Subtype::Scalar => Accepts::Scalar,
            Subtype::Vector => Accepts::Vector,
            Subtype::Categorical => Accepts::Categorical,
            Subtype::Point(_) => Accepts::Position,
        }
    }
}

fn shape(mode: &str) -> Result<Option<Shape>, GraphError> {
    Ok(assemble::occupant_shape(
        assemble::Kind::Map,
        &assemble::Occupant::Named(mode.into()),
    )?)
}

/// Whether the mode `mode` takes `what` at its first in-port.
pub fn takes(mode: &str, what: Arriving) -> Result<bool, GraphError> {
    let colour = shape(mode)?.is_some_and(Shape::takes_colour);
    let word = match what {
        Arriving::Colour => return Ok(colour),
        Arriving::Field(word) => word,
    };
    let d = assemble::declaration(assemble::Kind::Map, &assemble::Occupant::Named(mode.into()))?;
    // A value is taken as grey where a colour is.
    Ok(match (colour, d.described.ports.first()) {
        (true, _) => word == Accepts::Value,
        (false, Some(port)) => port.accepts.is_empty() || port.accepts.contains(&word),
        (false, None) => true,
    })
}

/// Puts `occupant` in `n`, a map going from one mode to another: the settings it had are kept under the mode it
/// leaves, and those the new mode last had come back. Whether it was such a change.
pub(crate) fn change(n: &mut Node, occupant: &Occupant) -> bool {
    let Some(from) = mode_of(n) else { return false };
    let mut next = n.clone();
    next.occupant = occupant.clone();
    let Some(to) = mode_of(&next) else {
        return false;
    };
    if from == to {
        return false;
    }
    next.modes.retain(|m| m.name != from);
    next.modes.push(Mode {
        name: from.to_owned(),
        params: std::mem::take(&mut next.params),
    });
    if let Some(at) = next.modes.iter().position(|m| m.name == to) {
        next.params = next.modes.remove(at).params;
    }
    *n = next;
    true
}

impl StainGraph {
    /// The node whose output arrives at in-port `port` of `to`, past reroutes.
    pub fn origin(&self, to: NodeId, port: usize) -> Option<NodeId> {
        let mut at = self.feeder(to, port)?;
        while self.node(at)?.kind == NodeKind::Reroute {
            at = self.feeder(at, 0)?;
        }
        Some(at)
    }

    /// What arrives at in-port `port` of `to`, where it is known: nothing for an unwired port, the identity, and a
    /// source that states no subtype.
    pub fn arriving(&self, to: NodeId, port: usize) -> Result<Option<Arriving>, GraphError> {
        match self.origin(to, port) {
            Some(from) => self.gives(from),
            None => Ok(None),
        }
    }

    /// What node `from` gives, where it is known; a reroute gives what arrives at it.
    pub fn gives(&self, from: NodeId) -> Result<Option<Arriving>, GraphError> {
        if self.node(from).is_some_and(|n| n.kind == NodeKind::Reroute) {
            return self.arriving(from, 0);
        }
        let out = self.ports_of(from)?.outputs.first().copied();
        Ok(out.and_then(|p| match p.ty {
            PortType::Vec3 => Some(Arriving::Colour),
            PortType::F32 => Some(Arriving::Field(Accepts::Value)),
            PortType::Field => p.subtype.map(|s| Arriving::Field(s.into())),
        }))
    }

    /// Node `to` after what arrives at its first in-port changed: a map in a mode that does not take it goes to the
    /// mode it last held that does, else to the first that does, one that gives the same type, a colour or a value,
    /// where there is one. Through a reroute, the maps it feeds.
    pub fn follow_into(&mut self, to: NodeId) -> Result<(), GraphError> {
        let Some(n) = self.node(to) else {
            return Ok(());
        };
        if n.kind == NodeKind::Reroute {
            return self.follow(to);
        }
        let (Some(mode), Some(what)) = (mode_of(n), self.arriving(to, 0)?) else {
            return Ok(());
        };
        if takes(mode, what)? {
            return Ok(());
        }
        let gives = |m: &str| Ok::<_, GraphError>(shape(m)?.map(Shape::output));
        let same = gives(mode)?;
        let mut next = None;
        for m in n.modes.iter().rev().map(|m| m.name.as_str()) {
            if next.is_none() && takes(m, what)? {
                next = Some(m.to_owned());
            }
        }
        let modes = names()?;
        for alike in [true, false] {
            for &m in &modes {
                if next.is_none() && takes(m, what)? && (!alike || gives(m)? == same) {
                    next = Some(m.to_owned());
                }
            }
        }
        match next {
            Some(m) => self.set_occupant(to, Occupant::Named(m)),
            None => Ok(()),
        }
    }

    /// Every map `from` feeds after what it gives changed ([`StainGraph::follow_into`]).
    pub fn follow(&mut self, from: NodeId) -> Result<(), GraphError> {
        let fed: Vec<NodeId> = self
            .wires()
            .into_iter()
            .filter(|w| w.from == from && w.port == 0)
            .map(|w| w.to)
            .collect();
        fed.into_iter().try_for_each(|to| self.follow_into(to))
    }
}
