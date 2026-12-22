//! The node palette (render_gui_spec Part II §7, "Add node"): what a single node can be made as, in groups. The sources
//! first, one entry per field a source reads, grouped as the field picker groups them; then every shader the inspector
//! offers a colour, a brightness and a post node, ours then yours. The drag-off-a-pin menu is this list filtered to the
//! entries with an in-port of the dragged type; a right-click palette or a search-to-add would read the same list.
//! The library is not a source of single nodes: it loads whole graphs (§11).
//!
//! What a node holds is read here and in the catalogue, never by the canvas: a removed colour or brightness node is
//! one holding None ([`holds_none`], [`to_none`]), the identity (colour_composition §4.1).

use engine::contract::render_state::{Node, NodeId, NodeKind, Occupant, PortType, StainGraph};
use engine::contract::stain::assembled::source_fields;
use engine::contract::stain::describe::Accepts;
use engine::contract::stain::edit::StainEdit;
use engine::contract::stain::modes::{self, Arriving};

use super::{controls, Content};

/// One entry: the node it adds.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// Its group's heading.
    pub group: String,
    /// The kind of node it adds.
    pub kind: NodeKind,
    /// What the node holds.
    pub occupant: Occupant,
    /// Its name.
    pub name: String,
    /// The node's in-ports' types, in order.
    pub ins: Vec<PortType>,
    /// Whether its first in-port, a field, takes a computed value too.
    pub value: bool,
}

/// The heading of a source group: the field picker's group's title after "Source · ".
pub fn source_group(title: &str) -> String {
    format!("Source · {title}")
}

/// The headings of the other kinds' groups.
pub fn kind_group(kind: NodeKind) -> &'static str {
    match kind {
        NodeKind::Map => "Map",
        NodeKind::Constant => "Constant",
        NodeKind::Math => "Maths",
        NodeKind::Reroute => "Reroute",
        NodeKind::Source => "Source",
        NodeKind::Combiner => "Combiner",
        NodeKind::Out => "OUT",
    }
}

/// The in-ports a node of `kind` holding `occupant` has; none where the graph refuses it.
fn ins(kind: NodeKind, occupant: &Occupant) -> Option<Vec<PortType>> {
    let mut g = StainGraph::new();
    let id = g.add(kind, occupant.clone()).ok()?;
    g.in_ports(id).ok()
}

/// Whether a node of `kind` holding `occupant` is a map whose field input takes a computed value.
fn takes_value(kind: NodeKind, occupant: &Occupant) -> bool {
    let Occupant::Named(name) = occupant else {
        return false;
    };
    kind == NodeKind::Map
        && modes::mode(name).is_some()
        && modes::takes(name, Arriving::Field(Accepts::Value)).unwrap_or(false)
}

/// Every entry, in the palette's order, the entries the graph would refuse left out.
pub fn entries(content: &Content) -> Vec<Entry> {
    let mut out = Vec::new();
    let fields = source_fields().unwrap_or_default();
    for (title, places) in controls::field_groups(&fields) {
        for j in places {
            let occupant = Occupant::Field(fields[j].clone());
            if let Some(ins) = ins(NodeKind::Source, &occupant) {
                out.push(Entry {
                    group: source_group(title),
                    kind: NodeKind::Source,
                    occupant,
                    name: controls::field_label(&fields[j]).to_owned(),
                    ins,
                    value: false,
                });
            }
        }
    }
    for kind in [
        NodeKind::Map,
        NodeKind::Combiner,
        NodeKind::Constant,
        NodeKind::Math,
    ] {
        for c in content.choices.iter().filter(|c| c.slot == kind) {
            if let Some(ins) = ins(kind, &c.occupant) {
                out.push(Entry {
                    group: kind_group(kind).to_owned(),
                    kind,
                    occupant: c.occupant.clone(),
                    name: c.name.to_owned(),
                    ins,
                    value: takes_value(kind, &c.occupant),
                });
            }
        }
    }
    out
}

/// The entries a wire of type `ty` can feed: those with an in-port of its type or that takes it, each with that port's place.
pub fn accepting(entries: Vec<Entry>, ty: PortType) -> Vec<(Entry, u32)> {
    entries
        .into_iter()
        .filter_map(|e| {
            let port = e
                .ins
                .iter()
                .position(|&t| t == ty)
                .or((ty == PortType::F32 && e.value).then_some(0))?;
            Some((e, u32::try_from(port).ok()?))
        })
        .collect()
}

/// `offered` less the map modes that do not take `what`: a wire into one would switch it to another mode at once, so the
/// node made would not be the node picked. All of them where what the wire carries is not known.
pub fn taking(offered: Vec<(Entry, u32)>, what: Option<Arriving>) -> Vec<(Entry, u32)> {
    let Some(what) = what else { return offered };
    offered
        .into_iter()
        .filter(|(e, _)| match &e.occupant {
            Occupant::Named(name) if e.kind == NodeKind::Map && modes::mode(name).is_some() => {
                modes::takes(name, what).unwrap_or(false)
            }
            _ => true,
        })
        .collect()
}

/// Whether node `n` holds None: the identity, an empty slot.
pub fn holds_none(n: &Node) -> bool {
    n.occupant == Occupant::None
}

/// The edit setting node `node` to None.
pub fn to_none(node: NodeId) -> StainEdit {
    StainEdit::Occupant {
        node,
        occupant: Occupant::None,
    }
}
