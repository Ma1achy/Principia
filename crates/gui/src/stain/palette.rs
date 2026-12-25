//! What the add menu lists: every node a single one can be made as, in groups. The sources first, one entry per field a
//! source reads, grouped as the field picker groups them; then every shader of the other kinds, ours then yours. Opened
//! off a pin it is this list filtered to what fits that pin. The library is not a source of single nodes: it loads whole
//! graphs.
//!
//! What a node holds is read here and in the catalogue, never by the canvas: a removed map is one holding None
//! ([`holds_none`]), the identity.

use engine::contract::render_state::{Node, NodeKind, Occupant, PortType, StainGraph};
use engine::contract::stain::assembled::source_fields;
use engine::contract::stain::describe::Accepts;
use engine::contract::stain::modes::{self, Arriving};
use engine::contract::stain::ports::Port;

use super::popup::Item;
use super::{controls, picture, Choice, Content};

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
    /// Its out-port; none where its type follows what is wired in.
    pub out: Option<Port>,
    /// What each field in-port takes, in order; any where it does not say.
    pub accepts: Vec<Vec<Accepts>>,
    /// The map put before it where the wire cannot feed it itself.
    pub through: Option<Box<Entry>>,
    /// Its row in the menu.
    pub item: Item,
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
        NodeKind::Reroute => "Utility",
        NodeKind::Source => "Source",
        NodeKind::Combiner => "Combiner",
        NodeKind::Out => "OUT",
    }
}

/// The in-ports and the out-port a node of `kind` holding `occupant` has; none where the graph refuses it.
fn ports(kind: NodeKind, occupant: &Occupant) -> Option<(Vec<PortType>, Option<Port>)> {
    let mut g = StainGraph::new();
    let id = g.add(kind, occupant.clone()).ok()?;
    let out = g.ports_of(id).ok()?.outputs.first().copied();
    Some((g.in_ports(id).ok()?, out))
}

/// What each field in-port of `c` takes: its `@port` lines' word, else its `@maps` line's `[categorical]`.
fn accepts(c: &Choice) -> Vec<Vec<Accepts>> {
    let d = &c.described;
    if d.ports.is_empty() && d.maps.contains("[categorical]") {
        return vec![vec![Accepts::Categorical]];
    }
    d.ports.iter().map(|p| p.accepts.clone()).collect()
}

/// The row of the shader `c` under `group`.
pub fn item(c: &Choice, group: &str) -> Item {
    let d = &c.described;
    Item::new(c.name, group, &d.about, &format!("{} {}", d.maps, c.from)).picture(picture::of(d))
}

/// Every entry, in the palette's order, the entries the graph would refuse left out.
pub fn entries(content: &Content) -> Vec<Entry> {
    let mut out = Vec::new();
    let fields = source_fields().unwrap_or_default();
    for (title, places) in controls::field_groups(&fields) {
        for j in places {
            let occupant = Occupant::Field(fields[j].clone());
            if let Some((ins, port)) = ports(NodeKind::Source, &occupant) {
                let group = source_group(title);
                out.push(Entry {
                    kind: NodeKind::Source,
                    occupant,
                    name: controls::field_label(&fields[j]).to_owned(),
                    ins,
                    out: port,
                    accepts: Vec::new(),
                    through: None,
                    item: controls::field_item(&fields[j], &group),
                    group,
                });
            }
        }
    }
    for kind in [
        NodeKind::Source,
        NodeKind::Map,
        NodeKind::Combiner,
        NodeKind::Constant,
        NodeKind::Math,
    ] {
        // A field is an entry of its own above.
        let field = |c: &&Choice| matches!(c.occupant, Occupant::Field(_));
        let listed = content.choices.iter().filter(|c| c.slot == kind);
        for c in listed.filter(|c| !field(c)) {
            if let Some((ins, port)) = ports(kind, &c.occupant) {
                let group = kind_group(kind);
                out.push(Entry {
                    group: group.to_owned(),
                    kind,
                    occupant: c.occupant.clone(),
                    name: c.name.to_owned(),
                    ins,
                    out: port,
                    accepts: accepts(c),
                    through: None,
                    item: item(c, group),
                });
            }
        }
    }
    if let Some((ins, port)) = ports(NodeKind::Reroute, &Occupant::None) {
        let group = kind_group(NodeKind::Reroute);
        let dot = picture::Picture::Drawn(vec![vec![[0.0, 0.2], [1.0, 0.8]]], vec![[0.5, 0.5]]);
        out.push(Entry {
            group: group.to_owned(),
            kind: NodeKind::Reroute,
            occupant: Occupant::None,
            name: "Reroute".to_owned(),
            ins,
            out: port,
            accepts: Vec::new(),
            through: None,
            item: Item::new("Reroute", group, "a bend point for a wire", "").picture(Some(dot)),
        });
    }
    out
}

/// Whether an in-port whose field words are `accepts` takes `what`, not known or not a field taken by any.
fn takes(accepts: Option<&Vec<Accepts>>, what: Option<Arriving>) -> bool {
    match (accepts, what) {
        (Some(words), Some(Arriving::Field(word))) => words.is_empty() || words.contains(&word),
        _ => true,
    }
}

/// The entries a wire of type `ty` carrying `what` can feed, each with the in-port it goes into: the first of its type
/// that takes it, else the first that takes it as another. A map mode that does not take it is left out: wired, it
/// would become another mode, not the one picked.
pub fn accepting(entries: Vec<Entry>, ty: PortType, what: Option<Arriving>) -> Vec<(Entry, u32)> {
    let scalar = what == Some(Arriving::Field(Accepts::Scalar));
    let bridge = scalar.then(|| value_map(&entries)).flatten().map(Box::new);
    entries
        .into_iter()
        .filter_map(|mut e| {
            if e.kind == NodeKind::Reroute {
                return Some((e, 0));
            }
            let mode = match &e.occupant {
                Occupant::Named(name) if e.kind == NodeKind::Map => modes::mode(name),
                _ => None,
            };
            if let (Some(mode), Some(what)) = (mode, what) {
                return modes::takes(mode, what).unwrap_or(false).then_some((e, 0));
            }
            let fits = |k: usize| takes(e.accepts.get(k), what);
            let own = (0..e.ins.len()).find(|&k| e.ins[k] == ty && fits(k));
            let port = own.or_else(|| {
                // A value where a field in-port says it takes one, or as grey where a colour is.
                (0..e.ins.len()).find(|&k| match e.ins[k] {
                    PortType::Field => {
                        ty == PortType::F32
                            && e.accepts
                                .get(k)
                                .is_some_and(|a| a.contains(&Accepts::Value))
                    }
                    other => other.takes(ty),
                })
            });
            if port.is_none() && bridge.is_some() && e.kind == NodeKind::Math {
                // The plan is unclear here; chose to put a map between a scalar and a maths node, because the
                // assembler reads a field wired into a value as unwired.
                e.through = bridge.clone();
                return Some((e, 0));
            }
            Some((e, u32::try_from(port?).ok()?))
        })
        .collect()
}

/// Whether the shader `c` stays itself with `what` wired into it: a map mode that does not take it would become another.
pub fn fits(c: &Choice, what: Option<Arriving>) -> bool {
    match (&c.occupant, what) {
        (Occupant::Named(name), Some(what)) if c.slot == NodeKind::Map => {
            modes::mode(name).is_none() || modes::takes(name, what).unwrap_or(false)
        }
        _ => true,
    }
}

/// The first of `entries` that is a map mode which takes a scalar and gives a value.
fn value_map(entries: &[Entry]) -> Option<Entry> {
    let scalar = Arriving::Field(Accepts::Scalar);
    let maps = |e: &&Entry| {
        let Occupant::Named(name) = &e.occupant else {
            return false;
        };
        e.out.is_some_and(|o| o.ty == PortType::F32) && modes::takes(name, scalar).unwrap_or(false)
    };
    let mut of = entries.iter().filter(|e| e.kind == NodeKind::Map);
    of.find(maps).cloned()
}

/// The entries whose output in-port `port` of node `to` of `g` takes.
pub fn feeding(entries: Vec<Entry>, g: &StainGraph, to: &Node, port: u32) -> Vec<(Entry, u32)> {
    let k = port as usize;
    let Some(ty) = g.in_ports(to.id).ok().and_then(|p| p.get(k).copied()) else {
        return Vec::new();
    };
    let words = engine::contract::stain::describe::describe_node(to)
        .ok()
        .and_then(|d| d.ports.get(k).map(|p| p.accepts.clone()));
    entries
        .into_iter()
        .filter(|e| {
            let Some(out) = e.out else {
                return e.kind == NodeKind::Reroute;
            };
            if out.ty == PortType::Field && ty == PortType::Field {
                return takes(
                    words.as_ref(),
                    out.subtype.map(|s| Arriving::Field(s.into())),
                );
            }
            let value = words.as_ref().is_some_and(|w| w.contains(&Accepts::Value));
            ty.takes(out.ty) || (ty == PortType::Field && out.ty == PortType::F32 && value)
        })
        .map(|e| (e, port))
        .collect()
}

/// Whether node `n` holds None: the identity, an empty slot.
pub fn holds_none(n: &Node) -> bool {
    n.occupant == Occupant::None
}
