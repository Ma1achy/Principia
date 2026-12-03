//! The editor a colour node's inspector shows (render_gui_spec Part II §9): chosen by the subtype the wire into its
//! field in-port carries, never by a toggle, and never a gate on the wire (§6). What the node holds stays on the graph,
//! so wiring back restores it; the editor flags the controls it has nothing to hold them in.

use engine::contract::render_state::{NodeId, NodeKind, StainGraph};
use engine::contract::stain::describe::{Control, Description};
use engine::contract::stain::ports::Subtype;

/// The editor of a colour node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Editor {
    /// A scalar: the gradient, built-in or custom stops.
    Gradient,
    /// A categorical: a swatch per class.
    Palette,
    /// A vector: the sites, their kernel and colours.
    SiteBlend,
    /// A point: a base and a stack of layers.
    Layers,
}

impl Editor {
    /// Its name, as the inspector's heading reads it.
    pub fn name(self) -> &'static str {
        match self {
            Editor::Gradient => "Gradient",
            Editor::Palette => "Palette",
            Editor::SiteBlend => "Site blend",
            Editor::Layers => "Layers",
        }
    }
}

/// What the inspector of a colour node shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Morph {
    pub editor: Editor,
    /// The uniforms of the node's controls the editor cannot hold, by name.
    pub unmappable: Vec<String>,
}

/// The editor for a field of `subtype`.
pub fn editor(subtype: Subtype) -> Editor {
    match subtype {
        Subtype::Scalar => Editor::Gradient,
        Subtype::Categorical => Editor::Palette,
        Subtype::Vector => Editor::SiteBlend,
        Subtype::Point(_) => Editor::Layers,
    }
}

/// Whether `editor` has a place for `control`.
///
/// The plan is unclear here; chose that only the gradient editor holds a gradient or a curve, because both map a
/// position along a scalar, which a class, a direction or a point does not have. Every other control carries over.
pub fn holds(editor: Editor, control: &Control) -> bool {
    editor == Editor::Gradient || !matches!(control, Control::Gradient(_) | Control::Curve)
}

/// The morph of node `id` of `g`, described by `d`: none where it is not a colour node or no subtype arrives on its
/// field in-port, which leaves the editor the node's own shader draws.
pub fn of(g: &StainGraph, id: NodeId, d: &Description) -> Option<Morph> {
    let n = g.node(id).filter(|n| n.kind == NodeKind::Colour)?;
    let subtype = g.ports_of(n.id).ok()?.inputs.first()?.subtype?;
    let editor = editor(subtype);
    let unmappable = d
        .controls
        .iter()
        .filter(|c| !holds(editor, &c.control))
        .map(|c| c.uniform.clone())
        .collect();
    Some(Morph { editor, unmappable })
}
