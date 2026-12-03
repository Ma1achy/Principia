//! What a direction is, said in a few words: a raw control line, or a physical one-quantity direction. A raw latent
//! direction is a constant line in the controls, and the softmax couples the masses, so a line along one mass logit
//! moves all three masses; a physical direction (only `m₀`, only `E`) is a curve with a residual convention. The
//! label comes from the axis kind ([`AxisKind`]), read off the chart's axis metadata, never from the name.

use engine::chart_authoring::axis::{AxisKind, Block, COORDINATES};

/// The label of the raw latent control `index` of the eight: the mass logits say they are a logit, the rest a control.
pub fn raw_control(index: usize) -> String {
    let block = Block::of(COORDINATES[index]);
    match block {
        Block::Mass => "one mass logit".to_owned(),
        Block::Config => "one config control".to_owned(),
        Block::Momentum => "one momentum control".to_owned(),
    }
}

/// The label of a direction of kind `kind` named `name` (the quantity for a physical one).
pub fn of_kind(kind: AxisKind, name: &str) -> String {
    match kind {
        AxisKind::RawLatent => "raw control".to_owned(),
        AxisKind::DerivedInBlock => format!("only {name}"),
        AxisKind::CrossBlockInvariant => format!("{name}, upstream held"),
        AxisKind::CoupledCurve => format!("{name} along its curve"),
    }
}

/// Whether a label of kind `kind` is a raw control line: the only kind whose line is the same everywhere.
pub fn is_raw(kind: AxisKind) -> bool {
    kind == AxisKind::RawLatent
}
