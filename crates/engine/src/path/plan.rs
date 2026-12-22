//! What the planner shows of a segment between two views (design § 17.9, "The named default"; § 17.11's table of held
//! quantities; export contract Part 3, "A morph's frames are recorded"): the arm the segment takes, the morph's flag and
//! the hold labels. The export planner (a later task) prints these rows; nothing here prices or runs a segment.
//!
//! **The named default** is a pure function of the two ends ([`named`]). Tilt, zoom and pan are operations the user
//! makes, built by their own constructors from one end, so they are never inferred from two views: a segment between
//! two views is one of
//! - `plane rotation`, for two latent views that differ in their plane alone (§ 17.7),
//! - `per-field`, for two views of one kernel map that differ in their window alone (Part 3's keyframe rule),
//! - `block line`, the state blend, for every other pair (§ 17.2).
//!
//! The per-axis blend and the pair-map bend are retired as morphs and offered as maps, so no arm of theirs is named.
//!
//! **Held quantities mid-morph** ([`mid_morph`]) read § 17.11's table. The block line runs no hold on the blend, so a
//! frame of it claims no held value except `I = 1`, which `place` and `C` give by construction; a path that holds
//! a quantity would hold it on the rows the table gives. A value on at one end only, or forbidden at either, is not held
//! on any path, and the planner labels it [`HOLD_OFF_MID_PATH`].

use super::{Map, PathError, View, ViewWindow};
use crate::chart_authoring::registry::Hold;

/// The planner's flag for a morph segment (export contract Part 3).
pub const MORPH_FLAG: &str = "a morph: every frame a different decoder";

/// The planner's label for a held quantity a frame does not hold.
pub const HOLD_OFF_MID_PATH: &str = "hold off mid-path";

/// The arm of a segment between two views.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Named {
    /// The geodesic of the two planes (§ 17.7).
    PlaneRotation,
    /// Several window fields eased on one `s` (Part 3).
    PerField,
    /// The state blend, block by block (§ 17.2).
    BlockLine,
}

impl Named {
    /// The arm's name in a planner row and a record.
    pub fn name(self) -> &'static str {
        match self {
            Named::PlaneRotation => "plane rotation",
            Named::PerField => "per-field",
            Named::BlockLine => "block line",
        }
    }

    /// Whether the arm is a morph, a change of map every frame of which is a different decoder.
    pub fn morph(self) -> bool {
        self == Named::BlockLine
    }
}

/// The named default of the segment from `a` to `b` (the module's note).
pub fn named(a: &View, b: &View) -> Named {
    let one_map = a.map == b.map && !matches!(a.map, Map::Blend(_));
    let free = a.pin.is_none() && b.pin.is_none() && a.anchor.is_none() && b.anchor.is_none();
    if !(one_map && free && a.tilt == b.tilt && a.pivot == b.pivot) {
        return Named::BlockLine;
    }
    let mut rest = b.sim.keyed();
    rest.plane = a.sim.plane.clone();
    rest.chart.window = a.sim.chart.window;
    if a.sim.keyed() != rest || a.sim.slice != b.sim.slice || a.sim.lock != b.sim.lock {
        return Named::BlockLine;
    }
    match a.window() {
        ViewWindow::Plane(_) => Named::PlaneRotation,
        ViewWindow::Chart(_) => Named::PerField,
    }
}

/// The segment from `a` to `b` on its named default: [`Segment::plane_rotation`](super::Segment::plane_rotation),
/// [`Segment::window_ease`](super::Segment::window_ease) or the block line.
pub fn between(a: &View, b: &View) -> Result<super::Segment, PathError> {
    match named(a, b) {
        Named::PlaneRotation => super::Segment::plane_rotation(a, b),
        Named::PerField => super::Segment::window_ease(a, b),
        Named::BlockLine => Ok(super::Segment::blend(a, b, super::BlendPath::BlockLine)),
    }
}

/// A hold at one end of a segment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EndHold {
    /// No hold.
    Off,
    /// The quantity held at `target`.
    On(Hold, f64),
    /// The end forbids the hold: its chart has no state that holds it.
    Forbidden(Hold),
    /// Held by the chart's own construction (`K`, `(ν, K)`), not by a step on the state.
    ByConstruction,
}

/// What a mid-morph frame says of a held quantity ([`mid_morph`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MidMorph {
    /// Nothing is held at either end.
    Nothing,
    /// Held at the same value as at both ends, within feasibility: the step runs on the blend.
    Held,
    /// Held at the eased target, `from + s(to − from)`; under a lock a centre edit, an excursion, with no bitwise claim.
    Eased {
        /// The target at `A`.
        from: f64,
        /// The target at `B`.
        to: f64,
    },
    /// The frame claims no held value and the planner does not label it: the path runs no hold, the table's row would
    /// hold it.
    Unclaimed,
    /// Not held, and labelled [`HOLD_OFF_MID_PATH`].
    Off,
}

impl MidMorph {
    /// The planner's label, where the row has one.
    pub fn label(self) -> Option<&'static str> {
        (self == MidMorph::Off).then_some(HOLD_OFF_MID_PATH)
    }
}

/// § 17.11's table of held quantities mid-morph for the ends' holds `a` and `b`, on a path that runs the hold on the
/// blend (`path_holds`) or not. On at one end only, or forbidden at either, is `Off` whatever the path; a row the table
/// holds is `Unclaimed` on a path that holds nothing.
pub fn mid_morph(a: EndHold, b: EndHold, path_holds: bool) -> MidMorph {
    use EndHold::*;
    let claim = |held: MidMorph| match path_holds {
        true => held,
        false => MidMorph::Unclaimed,
    };
    match (a, b) {
        (Off, Off) => MidMorph::Nothing,
        (Forbidden(_), _) | (_, Forbidden(_)) => MidMorph::Off,
        (On(..), Off) | (Off, On(..)) => MidMorph::Off,
        (On(qa, xa), On(qb, xb)) if qa == qb => match xa.to_bits() == xb.to_bits() {
            true => claim(MidMorph::Held),
            false => claim(MidMorph::Eased { from: xa, to: xb }),
        },
        (On(..), On(..)) => MidMorph::Off,
        (ByConstruction, ByConstruction) => claim(MidMorph::Held),
        (ByConstruction, _) | (_, ByConstruction) => MidMorph::Off,
    }
}

/// The planner's row for a segment between `a` and `b` with the ends' holds.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// The arm.
    pub arm: Named,
    /// The flags: [`MORPH_FLAG`] on a morph, [`HOLD_OFF_MID_PATH`] where the holds say so.
    pub flags: Vec<&'static str>,
}

/// The row of the segment from `a` to `b`, `ha` and `hb` the ends' holds.
pub fn row(a: &View, b: &View, ha: EndHold, hb: EndHold) -> Row {
    let arm = named(a, b);
    let mut flags = Vec::new();
    if arm.morph() {
        flags.push(MORPH_FLAG);
    }
    if let Some(label) = mid_morph(ha, hb, false).label() {
        flags.push(label);
    }
    Row { arm, flags }
}
