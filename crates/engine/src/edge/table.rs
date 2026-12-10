//! Each registry chart's edges: the kinds it declares per axis and side, and the default.
//!
//! An edge is `[axis][side]`, axis 0 the chart's `s` (`u`), axis 1 its `t` (`v`), side 0 past `0` and side 1 past `1`.
//! The rows follow chart_reference §5.4's table at each chart's default axes. Blank is allowed on every edge
//! ([`Edge::kind`]) and is no edge's default.
//!
//! The plan is unclear here; chose one row per registry name, with `ShapeSphere` the spherical map's and the
//! exponential map's `r = π` edge a separate constant ([`EXPONENTIAL`]), because the registry name does not say which
//! map the chart uses.

use super::{Edge, Kind};

/// An edge that continues the formula and may be clamped.
const AFFINE: Edge = Edge {
    default: Kind::Affine,
    also: &[Kind::Clamp],
};
/// An edge that clamps to the primary range's edge system.
const CLAMP: Edge = Edge {
    default: Kind::Clamp,
    also: &[],
};
/// An edge that squashes toward a true end.
const SATURATE: Edge = Edge {
    default: Kind::Saturate,
    also: &[Kind::Clamp],
};
/// An edge that unfolds onto the second sheet.
const UNFOLD: Edge = Edge {
    default: Kind::Unfold,
    also: &[Kind::Clamp],
};

/// The spherical map's `θ` edges: the coordinate repeats.
const WRAP: Edge = Edge {
    default: Kind::Wrap,
    also: &[],
};
/// The spherical map's poles.
const POLE: Edge = Edge {
    default: Kind::PoleCrossing,
    also: &[],
};

/// The exponential map's `r = π` edge: the repeat map, clamped to `−n₀` or blank.
pub const EXPONENTIAL: Edge = Edge {
    default: Kind::Repeat,
    also: &[Kind::Clamp, Kind::Affine],
};

/// The four edges of the registry chart `name`, `[axis][side]`; `None` for a name the registry does not list.
pub fn declared(name: &str) -> Option<[[Edge; 2]; 2]> {
    Some(match name {
        "Latent" => [[AFFINE; 2]; 2],
        "ShapeSphere" => [[WRAP; 2], [POLE; 2]],
        // The Euclid plane and the Burrau chart: the annotation axis clamps to the edge column, `ν` squashes toward
        // the zero-mass ends.
        "Burrau" | "EuclidPlane" => [[CLAMP; 2], [SATURATE; 2]],
        // `(θ, K)`: `θ` saturates past its zero-mass end; `K` clamps to the rest start below and continues above.
        "BurrauThetaK" => [[SATURATE; 2], [CLAMP, AFFINE]],
        // `(θ, L_z)`: the spin axis unfolds at the held `K`.
        "BurrauThetaLz" => [[SATURATE; 2], [UNFOLD; 2]],
        "BurrauThetaDeltaM" => [[SATURATE; 2], [SATURATE; 2]],
        // The warped invariant charts: the spin axis unfolds; `t < 0` clamps to the rest start, `t > 1` continues.
        "InvariantLE" | "InvariantLK" => [[UNFOLD; 2], [CLAMP, AFFINE]],
        "MassSimplex" => [[SATURATE; 2]; 2],
        // The mixed-axis chart takes each axis's own row: affine until a chart builder declares otherwise.
        "Mixed" => [[AFFINE; 2]; 2],
        // The third-body plane is unbounded and every finite `(ξ, η)` is a system, so the formula continues on all four
        // edges; its one missing point, `∞` (the 1–2 collision), is no edge.
        "ThirdBody" => [[AFFINE; 2]; 2],
        // `(a, c)` is an unbounded plane read through the view's window: the formula continues on all four edges, `a ≤ 0`
        // (no system: the 1–2 collision and below) being the chart's own rejection and not an edge.
        "JacobiAc" => [[AFFINE; 2]; 2],
        _ => return None,
    })
}
