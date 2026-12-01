//! The sim key's part of the edge kinds, and the view state's per-edge override.
//!
//! A kind that shows systems computed elsewhere re-addresses to the canonical quads and is off the sim key (wrap,
//! pole-crossing, the repeat map, and a clamp that is a repeat); a kind that shows new systems (unfold, saturate,
//! affine, and every other clamp) is on it. Blank shows none and is off it: switching to blank only drops quads from
//! the request set.
//!
//! The plan is unclear here; chose to hold the override as its own record beside the view, not as a field of
//! [`crate::path::View`], because every view literal and byte layout would move for a group that is all `None` today.

use super::table::{declared, EXPONENTIAL};
use super::{Edge, Kind};

/// The view's per-edge override, `[axis][side]`; `None` takes the registry row's default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EdgeKinds {
    /// The kind asked for on each edge.
    pub over: [[Option<Kind>; 2]; 2],
}

/// Whether the clamp on edge `[axis][side]` of the registry chart `name` is a repeat: every clamped pixel shows a
/// system the primary range's samples compute. The Euclid plane's `m` is the one (the decoder ignores it).
///
/// The plan is unclear here; chose the Euclid plane's annotation axis alone, because it is the only registry clamp
/// the plan names; a time axis before 0 joins when its chart is a registry row.
pub fn clamp_is_repeat(name: &str, axis: usize, _side: usize) -> bool {
    name == "EuclidPlane" && axis == 0
}

/// Whether `kind` on edge `[axis][side]` of `name` is on the sim key.
pub fn on_sim_key(name: &str, axis: usize, side: usize, kind: Kind) -> bool {
    match kind {
        Kind::Wrap | Kind::PoleCrossing | Kind::Repeat | Kind::Blank => false,
        Kind::Clamp => !clamp_is_repeat(name, axis, side),
        Kind::Unfold | Kind::Saturate | Kind::Affine => true,
    }
}

/// The registry name of the shape sphere under the exponential map, whose one declared edge is `r = π`.
pub const SHAPE_SPHERE_EXPONENTIAL: &str = "ShapeSphereExponential";

/// An edge no chart declares: blank, off the key.
const UNDECLARED: Edge = Edge {
    default: Kind::Blank,
    also: &[],
};

/// The four edges of `name`; the registry name `"ShapeSphere"` is the spherical map's, [`SHAPE_SPHERE_EXPONENTIAL`]
/// the exponential map's, which `resolve.rs` reads as [`EXPONENTIAL`] on `[0][0]`.
fn edges_of(name: &str) -> [[Edge; 2]; 2] {
    if name == SHAPE_SPHERE_EXPONENTIAL {
        return [[EXPONENTIAL, UNDECLARED], [UNDECLARED; 2]];
    }
    declared(name).expect("a registry chart")
}

/// The kind in force on each edge of `name`: the override where the edge allows it, else the default.
pub fn in_force(name: &str, kinds: &EdgeKinds) -> [[Kind; 2]; 2] {
    let edges = edges_of(name);
    std::array::from_fn(|a| {
        std::array::from_fn(|s| {
            let e = edges[a][s];
            e.kind(kinds.over[a][s]).unwrap_or(e.default)
        })
    })
}

/// The edge kinds' bytes of the sim key: per edge in `[axis][side]` order, 0 where its kind is off the key, else the
/// kind's tag. A view with every edge off the key adds only zeros, so switching a re-addressing kind to another moves
/// nothing.
pub fn sim_key_bytes(name: &str, kinds: &EdgeKinds) -> [u8; 4] {
    let f = in_force(name, kinds);
    let mut out = [0u8; 4];
    for a in 0..2 {
        for s in 0..2 {
            if on_sim_key(name, a, s, f[a][s]) {
                out[2 * a + s] = tag(f[a][s]);
            }
        }
    }
    out
}

fn tag(k: Kind) -> u8 {
    match k {
        Kind::Affine => 1,
        Kind::Wrap => 2,
        Kind::PoleCrossing => 3,
        Kind::Repeat => 4,
        Kind::Unfold => 5,
        Kind::Clamp => 6,
        Kind::Saturate => 7,
        Kind::Blank => 8,
    }
}

/// Whether switching from `before` to `after` asks for quads not already requested: the key moved, and the new
/// kind shows systems (a switch to blank only drops quads).
pub fn requests_new_quads(name: &str, before: &EdgeKinds, after: &EdgeKinds) -> bool {
    let f = in_force(name, after);
    let (kb, ka) = (sim_key_bytes(name, before), sim_key_bytes(name, after));
    (0..4).any(|i| kb[i] != ka[i] && ka[i] != 0 && f[i / 2][i % 2] != Kind::Blank)
}
