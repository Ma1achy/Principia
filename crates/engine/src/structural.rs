//! The structural presets: in-code stain graphs, as the coordinate presets are.
//!
//! - [`view`]: a structural debug view, `frag/debug/<id>.wgsl` (`s_depth`, `s_state`, `s_impurity`, …), a colour
//!   occupant reading `ctx.quad`, fed the zero source its input does not read, into `OUT`, as the debug catalogue
//!   bakes a view (`render::registry::Catalogue`).
//! - [`overlay`]: a recolour appended before `OUT`: the fallback tint (`fallback_tint`) or the pending hatch
//!   (`pending_hatch`), which read `ctx.quad`.
//!
//! The boundary lines of quads and tiles are not here: they are lines of the line engine's overlay pass (the Overlays
//! menu's tile bounds), never a node of the stain graph.
//!
//! [`view`]: crate::structural::view
//! [`overlay`]: crate::structural::overlay

use render::registry;

use crate::stain::{GraphError, NodeId, NodeKind, Occupant, StainGraph};

/// The structural debug views, each `frag/debug/<id>.wgsl` (debug_tooling_plan §F's table, in its order).
pub use render::structural::VIEWS;

/// The source of the zero field: the input a structural view takes and does not read.
fn zero() -> Occupant {
    Occupant::Custom(registry::ZERO_SOURCE.to_owned())
}

/// The structural view `id` (one of [`VIEWS`]), its occupant the registry's `debug/<id>`: the zero source into it,
/// it into the pass-through combiner's colour port.
pub fn view(id: &str) -> Result<StainGraph, GraphError> {
    if !VIEWS.contains(&id) {
        return Err(GraphError(format!("`{id}` is no structural view")));
    }
    let entries = registry::registry().map_err(|e| GraphError(e.to_string()))?;
    let source = entries
        .into_iter()
        .find(|e| e.id == format!("debug/{id}"))
        .map(|e| e.source)
        .ok_or_else(|| GraphError(format!("the registry has no `debug/{id}`")))?;
    let out = out_of(&StainGraph::new())?;
    let mut g = StainGraph::new();
    let s = g.add(NodeKind::Source, zero())?;
    let c = g.add(NodeKind::Map, Occupant::Custom(source))?;
    g.connect(s, c, 0)?;
    g.connect(c, out, 0)?;
    Ok(g)
}

/// The id of the node feeding `OUT`.
fn tail(g: &StainGraph) -> Result<NodeId, GraphError> {
    let out = out_of(g)?;
    g.wires()
        .into_iter()
        .find(|w| w.to == out && w.port == 0)
        .map(|w| w.from)
        .ok_or_else(|| GraphError("nothing feeds OUT".to_owned()))
}

/// The id of `g`'s `OUT`.
fn out_of(g: &StainGraph) -> Result<NodeId, GraphError> {
    g.nodes()
        .find(|n| n.kind == NodeKind::Out)
        .map(|n| n.id)
        .ok_or_else(|| GraphError("the graph has no OUT".to_owned()))
}

/// Appends a recolour map occupied by `occupant` before `OUT`: fed what fed `OUT`, feeding `OUT`. Its id. The
/// fallback tint and the pending hatch are drawn this way: over the picture, from `ctx.quad`, never part of what a
/// stain draws.
pub fn overlay(g: &mut StainGraph, occupant: Occupant) -> Result<NodeId, GraphError> {
    let from = tail(g)?;
    let out = out_of(g)?;
    let p = g.add(NodeKind::Map, occupant)?;
    g.connect(from, p, 0)?;
    g.connect(p, out, 0)?;
    Ok(p)
}

/// The colour map of a structural view ([`view`]): the one feeding `OUT`.
pub fn colour_node(g: &StainGraph) -> Option<NodeId> {
    tail(g).ok()
}
