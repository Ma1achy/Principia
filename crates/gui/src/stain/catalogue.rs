//! The editor's tables that no graph changes, built once from the registry (`engine::contract::stain::assembled`) and
//! the preset files (`engine::contract::stain::preset`): the library's groups of whole stains, the graph each loads, and
//! the shaders a node can be given. A shader that is a part of a stain is in the add menu, never in the library. A
//! folder's shaders join the choices ([`Catalogue::with`]), after ours.

use std::sync::{Arc, OnceLock};

use engine::contract::render_state::{NodeKind, Occupant, StainGraph};
use engine::contract::stain::assembled::{library, node_source, source_fields, Entry};
use engine::contract::stain::describe::{from_source, Description, UniformType};
use engine::contract::stain::folder::Folder;
use engine::contract::stain::preset::{self, group_of, DebugGroup, Section, Shows};
use engine::contract::stain::saved::FIELD_SOURCE;

use super::search::Index;
use super::yours::origin;
use super::{intern, Group, Row};

/// A shader the inspector offers a node.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    /// The kind of node it fills.
    pub slot: NodeKind,
    /// The occupant it sets.
    pub occupant: Occupant,
    /// Its name.
    pub name: &'static str,
    /// Its source: a node is this choice when its own source is this text.
    pub source: String,
    /// Where it comes from, as its tooltip says.
    pub from: String,
    /// What its source declares.
    pub described: Description,
}

/// What the library and the inspector list.
#[derive(Clone, Debug, PartialEq)]
pub struct Tables {
    /// The library's groups, in the order their first rows have in it.
    pub groups: Arc<[Group]>,
    /// How many entries it holds.
    pub modes: u32,
    /// Each row's graph, by its place in the library.
    pub graphs: Arc<[StainGraph]>,
    /// The shaders a node can be given, each kind's in the library's order, the field source first.
    pub choices: Arc<[Choice]>,
}

/// The shaders of a folder the tables list, the rest counted.
// A bound on the rows drawn each frame: the rest stay usable by the stains that hold them, and the panel says how many.
pub const LISTED: usize = 256;

/// The tables.
pub struct Catalogue {
    /// What the registry lists.
    pub tables: Tables,
    /// The [`Sources`] of each row's graph.
    sources: Vec<Option<Sources>>,
    /// Why a table could not be built, for the Problems pane.
    pub problems: Vec<String>,
}

impl Catalogue {
    /// The row whose graph is `g`, its params aside but a field they pick, whether `g` names its shaders or holds their
    /// texts. Of several, which differ in their params alone as the site-blend presets do, the one sharing the most of
    /// `g`'s params, the first of equals: an edited preset stays its own row.
    pub fn loaded(&self, g: &StainGraph) -> Option<usize> {
        let of = sources(g)?;
        let shared = |row: usize| {
            let preset = &self.tables.graphs[row];
            g.nodes()
                .filter_map(|n| Some((n, preset.node(n.id)?)))
                .flat_map(|(n, m)| {
                    n.params
                        .iter()
                        .filter(|(k, v)| m.params.get(*k) == Some(*v))
                })
                .count()
        };
        (0..self.sources.len())
            .filter(|&row| self.sources[row].as_ref() == Some(&of))
            .rev()
            .max_by_key(|&row| shared(row))
    }

    /// The tables with `folder`'s shaders in them, among its kind's choices, the first [`LISTED`]
    /// by id.
    // The plan is unclear here; a shader of yours under `debug/` is offered to a node, though ours are not, because it
    // has no whole stain to load and could not be used otherwise.
    pub fn with(&self, folder: &Folder) -> Tables {
        let mut choices = self.tables.choices.to_vec();
        for shader in folder.shaders().take(LISTED) {
            let source = &shader.entry.source;
            let Ok(described) = from_source(shader.kind(), Some(source), &Default::default())
            else {
                continue;
            };
            let (name, from) = (intern(&described.name), origin(shader));
            choices.push(Choice {
                slot: shader.kind(),
                occupant: shader.occupant(),
                name,
                source: source.clone(),
                from,
                described,
            });
        }
        Tables {
            choices: choices.into(),
            ..self.tables.clone()
        }
    }
}

/// A graph's live nodes, each its kind, its source with any field it picks ([`super::needs::read_as`]) and the nodes
/// that feed it.
type Sources = Vec<(NodeKind, Option<String>, Vec<Option<usize>>)>;

fn sources(g: &StainGraph) -> Option<Sources> {
    let nodes = g.canonical().ok()?.nodes;
    nodes
        .into_iter()
        .map(|n| {
            let read_as = super::needs::read_as(n.kind, &n.occupant, &n.params);
            let mut source = node_source(n.kind, &read_as).ok()?;
            // A field a map's `field` parameter picks is a setting of its occupant, which its code does not show: two
            // maps of one shader reading different fields are different rows.
            if let (Some(text), Ok(uniforms)) = (
                source.as_mut(),
                engine::render::assemble::declaration(n.kind.into(), &(&n.occupant).into())
                    .map(|d| d.uniforms),
            ) {
                for u in uniforms.iter().filter(|u| u.ty == UniformType::Field) {
                    let at = n.params.get(&u.name).map_or(&u.default, |v| v);
                    let field = at
                        .first()
                        .and_then(|i| super::controls::field_names().get(*i as usize));
                    text.push_str(&format!(
                        "\n// {} = {}",
                        u.name,
                        field.map_or("?", String::as_str)
                    ));
                }
            }
            Some((n.kind, source, n.inputs))
        })
        .collect()
}

/// The fragment key of `g`: what its code is compiled under, its params not in it.
pub fn key(g: &StainGraph) -> Option<u64> {
    Some(g.canonical().ok()?.fragment_key())
}

/// The [`Catalogue`], built on first use and kept.
pub fn catalogue() -> &'static Catalogue {
    static CATALOGUE: OnceLock<Catalogue> = OnceLock::new();
    CATALOGUE.get_or_init(build)
}

pub(crate) fn build() -> Catalogue {
    let mut problems = Vec::new();
    let entries = library().unwrap_or_else(|why| {
        problems.push(format!("the library: {why}"));
        Vec::new()
    });
    let fields = source_fields().unwrap_or_else(|why| {
        problems.push(format!("the source fields: {why}"));
        Vec::new()
    });
    let mut choices = Vec::new();
    let mut offer = |slot: NodeKind, occupant: Occupant, name: &str, id: &str| match node_source(
        slot, &occupant,
    ) {
        Ok(source) => match from_source(slot, source.as_deref(), &Default::default()) {
            Ok(described) => choices.push(Choice {
                slot,
                occupant,
                name: intern(name),
                source: source.unwrap_or_default(),
                from: ours(id),
                described,
            }),
            Err(why) => problems.push(format!("{name}: {why}")),
        },
        Err(why) => problems.push(format!("{name}: {why}")),
    };
    // The one field source, offered as "Field" in its own spelling, `Occupant::Field`, at the field it defaults to; the
    // field is then chosen with its picker. Its registry entry is not offered again below.
    let field_source = entries.iter().find(|e| is_field_source(e.slot, &e.name));
    let default = field_source.and_then(|e| {
        let c = e
            .description
            .controls
            .iter()
            .find(|c| c.uniform == FIELD_SOURCE)?;
        fields.get(*c.default.first()? as usize).cloned()
    });
    let unoffered = match (field_source, default) {
        (Some(e), Some(f)) => {
            offer(NodeKind::Source, Occupant::Field(f), FIELD, &e.id);
            None
        }
        _ => Some(format!(
            "{FIELD}: no shipped `{FIELD_SOURCE}` source with a default field"
        )),
    };
    // The plan is unclear here; chose to offer a node every shader of its kind but the debug views, because those are
    // whole stains the library loads.
    for e in entries
        .iter()
        .filter(|e| !e.debug && !is_field_source(e.slot, &e.name))
    {
        let occupant = Occupant::Named(e.name.clone());
        offer(e.slot, occupant, &e.description.name, &e.id);
    }
    problems.extend(unoffered);
    let presets = preset::library().unwrap_or_else(|why| {
        problems.push(format!("the presets: {why}"));
        Vec::new()
    });
    let mut listed: Vec<(&'static str, Listed)> = Vec::new();
    for shows in Shows::ALL {
        let of = presets.iter().filter(|p| p.shows == Some(shows));
        listed.extend(of.map(|p| (shows.name(), Listed::preset(p))));
    }
    let debug: Vec<&Entry> = entries.iter().filter(|e| e.debug).collect();
    for group in DebugGroup::ALL {
        let of = presets.iter().filter(|p| p.group == Some(group));
        listed.extend(of.map(|p| (DEBUG, Listed::preset(p))));
        for e in debug.iter().filter(|e| group_of(&e.id) == Some(group)) {
            let name = &e.description.name;
            let shared = debug.iter().filter(|v| v.description.name == *name);
            let name = match shared.count() {
                0 | 1 => name.clone(),
                _ => told_apart(e),
            };
            match &e.graph {
                Some(graph) => listed.push((
                    DEBUG,
                    Listed {
                        name,
                        from: ours(&e.id),
                        locked: e.locked,
                        measure: None,
                        graph: graph.clone(),
                    },
                )),
                None => problems.push(format!("{name}: a debug view with no stain")),
            }
        }
    }
    let mut groups: Vec<Group> = Vec::new();
    let mut graphs = Vec::new();
    for (title, of) in listed {
        let row = Row {
            place: graphs.len(),
            name: intern(&of.name),
            index: Index::new(&of.name, &[title, of.measure.as_deref().unwrap_or("")]),
            key: super::key::of(&of.graph),
            from: of.from,
            locked: of.locked,
            measure: of.measure,
        };
        graphs.push(of.graph);
        match groups.last_mut().filter(|g| g.title == title) {
            Some(group) => group.rows.push(row),
            None => groups.push(Group {
                title,
                rows: vec![row],
            }),
        }
    }
    Catalogue {
        sources: graphs.iter().map(sources).collect(),
        tables: Tables {
            modes: u32::try_from(graphs.len()).unwrap_or(u32::MAX),
            groups: groups.into(),
            graphs: graphs.into(),
            choices: choices.into(),
        },
        problems,
    }
}

/// The name of the one source that reads a field of the run, chosen with its picker.
pub const FIELD: &str = "Field";

/// Whether the shipped shader `name` of `slot` is the field source.
fn is_field_source(slot: NodeKind, name: &str) -> bool {
    slot == NodeKind::Source && name == FIELD_SOURCE
}

/// The heading of the debug views, after what the stains show.
pub const DEBUG: &str = "Debug";

/// The name of a debug view that shares its name with another (the derived `ftle` and the payload's):
/// the name, then its source's own group, `ftle (derived)`.
pub fn told_apart(e: &Entry) -> String {
    let d = &e.description;
    let from = d.group.strip_prefix("Debug · ").unwrap_or(&d.group);
    format!("{} ({from})", d.name)
}

/// A row as the library lists it, before its place is known.
struct Listed {
    name: String,
    from: String,
    locked: bool,
    measure: Option<String>,
    graph: StainGraph,
}

impl Listed {
    fn preset(p: &preset::Preset) -> Self {
        let dir = match p.section {
            Section::Production => "production",
            Section::Debug => "debug",
        };
        Self {
            locked: p.locked(),
            from: ours(&format!("presets/{dir}/{}", p.id)),
            name: p.name.clone(),
            measure: p.measure.clone(),
            graph: p.graph.clone(),
        }
    }
}

/// Where the shipped source `id` comes from.
pub fn ours(id: &str) -> String {
    format!("ours · {id}")
}
