//! Each registry chart's edges: the kinds it declares per axis and side, and the default.
//!
//! An edge is `[axis][side]`, axis 0 the chart's `s` (`u`), axis 1 its `t` (`v`), side 0 past `0` and side 1 past `1`.
//! An axis that repeats takes its edges from its [`Repetition`], the one declaration quad reuse reads too: a period
//! wraps and a pole crossing crosses and shifts its partner ([`axis_edges`]). An axis that does not repeat keeps the
//! kinds of the chart's rows (chart_reference §5.4's table). Blank is allowed on every edge ([`Edge::kind`]) and is
//! no edge's default.
//!
//! The plan is unclear here; chose one row per registry name for the axes that do not repeat, and each axis's
//! repetition from its mapping at the chart's default axes ([`default_repetitions`]), with the exponential map's
//! `r = π` edge a separate constant ([`EXPONENTIAL`]), because the registry name does not say which map the chart uses.

use super::{Edge, Kind};
use crate::chart_authoring::axis::{unit, Repetition};
use kernel::chart::mixed::Coordinate;
use kernel::chart::ShapeMap;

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

/// An edge past which the coordinate repeats.
const WRAP: Edge = Edge {
    default: Kind::Wrap,
    also: &[],
};
/// An edge at a pole.
const POLE: Edge = Edge {
    default: Kind::PoleCrossing,
    also: &[],
};

/// The exponential map's `r = π` edge: the repeat map, clamped to `−n₀` or blank.
pub const EXPONENTIAL: Edge = Edge {
    default: Kind::Repeat,
    also: &[Kind::Clamp, Kind::Affine],
};

/// The edges of one axis: what its repetition makes of them where it repeats, `base` where it does not. A pole
/// crossing is the repetition that moves the partner, so it outranks a period; a mirror alone is no edge (the
/// reflected system is a different one, drawn).
pub fn axis_edges(base: [Edge; 2], repetition: &Repetition) -> [Edge; 2] {
    if repetition.pole.is_some() {
        [POLE; 2]
    } else if repetition.period.is_some() {
        [WRAP; 2]
    } else {
        base
    }
}

/// The repetition of each axis of the registry chart `name` at its default axes, derived from the axes' mappings: the
/// spherical shape sphere's `θ` and `φ`, and the latent chart's plane `z_α × z_β`. Other charts' axes do not repeat.
pub fn default_repetitions(name: &str) -> [Repetition; 2] {
    match name {
        "ShapeSphere" => Repetition::shape_sphere(ShapeMap::Spherical),
        "Latent" => {
            [Coordinate::ZAlpha, Coordinate::ZBeta].map(|c| Repetition::along(&unit(c), None))
        }
        _ => [Repetition::none(); 2],
    }
}

/// The four edges of the registry chart `name` on axes that repeat as `repetitions`, `[axis][side]`; `None` for a name
/// the registry does not list. For a latent plane the axes' repetitions are the plane's own
/// ([`Repetition::along`]), not the default's.
pub fn declared_on(name: &str, repetitions: &[Repetition; 2]) -> Option<[[Edge; 2]; 2]> {
    let rows = rows(name)?;
    Some([0, 1].map(|a| axis_edges(rows[a], &repetitions[a])))
}

/// The four edges of the registry chart `name` at its default axes, `[axis][side]`; `None` for a name the registry
/// does not list.
pub fn declared(name: &str) -> Option<[[Edge; 2]; 2]> {
    declared_on(name, &default_repetitions(name))
}

/// The kinds of the axes' edges where they do not repeat.
fn rows(name: &str) -> Option<[[Edge; 2]; 2]> {
    Some(match name {
        "Latent" | "ShapeSphere" => [[AFFINE; 2]; 2],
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
        // An unbounded plane read through the view's window: the formula continues on all four edges, a pair of ratios that
        // closes no triangle being the chart's own rejection and not an edge.
        "SideRatio" => [[AFFINE; 2]; 2],
        // A velocity is a system at every finite `(p₁, p₂)`, bound or not: the formula continues on all four edges, the
        // negative quadrants being the time-reversed and mirrored systems.
        "SuvakovPlane" => [[AFFINE; 2]; 2],
        _ => return None,
    })
}
