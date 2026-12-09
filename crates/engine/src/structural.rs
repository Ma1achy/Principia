//! The structural presets: in-code stain graphs, as the coordinate presets are.
//!
//! - [`view`]: a structural debug view, `frag/debug/<id>.wgsl` (`s_depth`, `s_state`, `s_impurity`, …), a colour
//!   occupant reading `ctx.quad`, fed the zero source its input does not read, into `OUT`, as the debug catalogue
//!   bakes a view (`render::registry::Catalogue`).
//! - [`boundaries`]: the boundary overlay, the recolour `edge_line`, before `OUT`, at its [`Level`]: quad
//!   boundaries, tile boundaries, or both, over a flat mid-grey.
//! - [`overlay`]: a recolour appended before `OUT`: the boundary overlay over any view, or the fallback tint
//!   (`fallback_tint`) and pending hatch (`pending_hatch`), which read `ctx.quad`.
//!
//! [`view`]: crate::structural::view
//! [`boundaries`]: crate::structural::boundaries
//! [`overlay`]: crate::structural::overlay
//! [`Level`]: crate::structural::Level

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
/// boundary lines over any view, the fallback tint and the pending hatch are drawn this way: over the picture, from
/// `ctx.quad`, never part of what a stain draws.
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

/// What the boundary overlay draws (`edge_line`'s `level`): the quad boundaries, from `ctx.quad.uv`; the tile
/// boundaries, from `ctx.tile.uv`; or both.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Quad = 0,
    Tile = 1,
    Both = 2,
}

/// The boundary overlay at `level` over the flat mid-grey (the colour constant's default): `edge_line`, its `level`
/// set and its other params their defaults.
pub fn boundaries(level: Level) -> Result<StainGraph, GraphError> {
    let mut g = StainGraph::new();
    let out = out_of(&g)?;
    let grey = g.add(NodeKind::Constant, Occupant::Named("colour".to_owned()))?;
    // The flat mid-grey nothing behind OUT draws: OKLab (0.6, 0, 0), whose linear value is L³.
    let linear = f64::from(0.6_f32 * 0.6 * 0.6);
    g.set_param(grey, "colour", vec![linear; 3])?;
    g.connect(grey, out, 0)?;
    let p = overlay(&mut g, Occupant::Named("edge_line".to_owned()))?;
    g.set_param(p, "level", vec![f64::from(level as u32)])?;
    Ok(g)
}
