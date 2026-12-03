//! Points of interest's maths (design `principia_chart_composition.md` § 10.5): a saved state, where a chart shows it,
//! and the "similar systems" near-match. Display only: nothing here reaches a sim key, a payload or a statistic.
//!
//! - **The point** ([`Point`], [`PointStore`]) is the signed starting state, its fifteen `(m, r, p)` words with its
//!   mirror half kept. The store is its own document group beside `SimConfig` and `RenderState`, so a point cannot be on
//!   the sim key: nothing the key reads holds one.
//! - **The mark** ([`mark`], [`mark_blend`]) is `kernel::encode::place` read for a point: filled where the residual is
//!   within the lock's tolerance (the chart passes through the point), hollow at the nearest chart point otherwise, its
//!   off-slice distance the residual. There is no second placement here; a blend frame goes through
//!   [`crate::blend_place::place_blend`], the route a frame with no inverse takes.
//! - **The near-match** ([`match_measure`]) compares registry rows at the point's `I = 1` representative, so a row
//!   fixed by the gauge reads at the scale the chart's pixels decode in. A size-only row is refused: it is the same at
//!   every state.

use kernel::canon;
use kernel::decode::Ic;
use kernel::encode::place::{self, Place, Placement, Settings, Status};
use kernel::encode::SimplexClamp;
use kernel::generated::links::Selection;

use crate::chart_authoring::registry::{Class, Registry, Row, Scale};

/// The near-match tolerance: a pixel matches where each property is within this fraction of its range over the frame
/// of the point's value. A calibration, set by measurement (`points_of_interest_maths`).
pub const NEAR_MATCH_TOLERANCE: f64 = ledger::constants::NEAR_MATCH_TOLERANCE.number();

/// A saved point: a name and the signed starting state.
#[derive(Clone, Debug, PartialEq)]
pub struct Point {
    /// The point's name, unique in its store.
    pub name: String,
    /// The signed state: no mirror step, never folded.
    pub state: Ic<f64>,
}

/// Why a point is refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PointError {
    /// The name is empty.
    EmptyName,
    /// A point of this name is saved.
    Duplicate(String),
    /// A word of the state is not finite.
    NotFinite,
}

/// The saved points. Not a field of `SimConfig` or `RenderState`: nothing the sim key or the render key reads holds one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PointStore {
    points: Vec<Point>,
}

impl PointStore {
    /// Saves `state` as `name`.
    pub fn save(&mut self, name: &str, state: Ic<f64>) -> Result<(), PointError> {
        if name.is_empty() {
            return Err(PointError::EmptyName);
        }
        if self.get(name).is_some() {
            return Err(PointError::Duplicate(name.to_owned()));
        }
        let words = state
            .m
            .iter()
            .chain(state.r.iter().flatten())
            .chain(state.p.iter().flatten());
        if !words.into_iter().all(|w| w.is_finite()) {
            return Err(PointError::NotFinite);
        }
        self.points.push(Point {
            name: name.to_owned(),
            state,
        });
        Ok(())
    }

    /// Removes `name`; whether it was there.
    pub fn remove(&mut self, name: &str) -> bool {
        let before = self.points.len();
        self.points.retain(|p| p.name != name);
        self.points.len() != before
    }

    /// The point `name`.
    pub fn get(&self, name: &str) -> Option<&Point> {
        self.points.iter().find(|p| p.name == name)
    }

    /// Every point, in the order saved.
    pub fn points(&self) -> &[Point] {
        &self.points
    }
}

/// How a chart shows a point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mark<const K: usize> {
    /// The chart passes through the point: a filled star at `at`, within the lock's tolerance. `points` holds every point of a
    /// fold within that tolerance, the nearest first, `at` among them.
    Filled {
        /// The chart point.
        at: [f64; 2],
        /// The residual, at most the tolerance.
        off_slice: f64,
        /// The placement's points.
        points: [[f64; 2]; K],
        /// How many of `points` hold a point.
        count: usize,
    },
    /// The chart does not pass through the point: a hollow star at the nearest chart point, labelled with the distance.
    Hollow {
        /// The nearest chart point.
        at: [f64; 2],
        /// The off-slice distance: the residual in the block metric.
        off_slice: f64,
        /// The placement's points.
        points: [[f64; 2]; K],
        /// How many of `points` hold a point.
        count: usize,
    },
    /// No star: the point leaves the chart or the solve did not converge; the status says which.
    Absent(Status),
}

/// The mark `placement` gives: filled where the residual is within `settings.tolerance`, the lock's tolerance.
pub fn mark_of<const K: usize>(placement: &Placement<K>, tolerance: f64) -> Mark<K> {
    match placement.status {
        Status::Left => Mark::Absent(Status::Left),
        // An ill-conditioned minimiser is not isolated, so no star claims it.
        Status::IllConditioned => Mark::Absent(Status::IllConditioned),
        Status::Placed if placement.residual <= tolerance => Mark::Filled {
            at: placement.point,
            off_slice: placement.residual,
            points: placement.points,
            count: placement.count,
        },
        Status::Placed => Mark::Hollow {
            at: placement.point,
            off_slice: placement.residual,
            points: placement.points,
            count: placement.count,
        },
    }
}

/// The mark of `point` on `chart`: `place`'s answer, from `seeds`.
pub fn mark<S, P, const K: usize>(
    chart: &P,
    point: &Point,
    seeds: &[[f64; 2]; K],
    settings: &Settings,
) -> Mark<K>
where
    S: Selection,
    S::MassLink: SimplexClamp,
    P: Place,
{
    mark_of(
        &place::place::<S, P, K>(chart, &point.state, seeds, settings),
        settings.tolerance,
    )
}

/// The mark of `point` on a blend frame: [`crate::blend_place::place_blend`]'s answer, the end's own route at `s = 0`
/// and `s = 1`.
#[allow(clippy::too_many_arguments)]
pub fn mark_blend<S, L, A, B, const K: usize>(
    blend: &crate::path::blend::Blend,
    leaves: &L,
    ends: (&A, &B),
    step: f64,
    point: &Point,
    seeds: &[[f64; 2]; K],
    settings: &Settings,
) -> Mark<K>
where
    S: Selection,
    S::MassLink: SimplexClamp,
    L: crate::path::blend::Leaves,
    A: Place,
    B: Place,
{
    mark_of(
        &crate::blend_place::place_blend::<S, L, A, B, K>(
            blend,
            leaves,
            ends,
            step,
            &point.state,
            seeds,
            settings,
        ),
        settings.tolerance,
    )
}

/// The pixel of a chart address on a `side × side` frame, where the address is inside it.
pub fn pixel_of(at: [f64; 2], side: usize) -> Option<[usize; 2]> {
    let n = side as f64;
    let inside = |c: f64| (0.0..1.0).contains(&c);
    (inside(at[0]) && inside(at[1])).then(|| [(at[0] * n) as usize, (at[1] * n) as usize])
}

/// Why a near-match is refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MatchError {
    /// No properties were picked.
    NoProperties,
    /// The row is not in the registry.
    Unknown(String),
    /// The row has no forward of its own, or is a functional.
    NoForward(String),
    /// The row is the same at every `I = 1` state.
    SizeOnly(String),
}

/// The rows named, checked as properties a match may read.
pub fn properties<'a>(registry: &'a Registry, names: &[&str]) -> Result<Vec<&'a Row>, MatchError> {
    if names.is_empty() {
        return Err(MatchError::NoProperties);
    }
    names
        .iter()
        .map(|&n| {
            let row = registry
                .row(n)
                .ok_or_else(|| MatchError::Unknown(n.to_owned()))?;
            if row.scale == Scale::SizeOnly {
                return Err(MatchError::SizeOnly(n.to_owned()));
            }
            if row.forward.is_none() || matches!(row.class, Class::Functional | Class::Unclassified)
            {
                return Err(MatchError::NoForward(n.to_owned()));
            }
            Ok(row)
        })
        .collect()
}

/// A row's value at `state`, read at the state's `I = 1` representative (centre of mass, rotation and scale removed, no
/// mirror step). The chart's pixels decode there, so a gauge-fixed row of a saved point and of a pixel are compared at
/// one scale. `None` where the value is not finite.
pub fn value_at(row: &Row, state: &Ic<f64>) -> Option<f64> {
    let canonical = canon::canonicalise(state).ic;
    let v = (row.forward?)(&canonical);
    v.is_finite().then_some(v)
}

/// The half period an angle-like row's difference is wrapped to.
const HALF_TURN: f64 = core::f64::consts::PI;

fn difference(row: &Row, a: f64, b: f64) -> f64 {
    let d = a - b;
    if row.angle_like {
        let wrapped = d - core::f64::consts::TAU * libm::round(d / core::f64::consts::TAU);
        wrapped.abs()
    } else {
        d.abs()
    }
}

/// The near-match measure of every pixel of a frame: `states[i]` is the state pixel `i` shows (`None` for a blank), and
/// the answer's `i`th entry is `maxₖ |fₖ(state) − fₖ(point)| / Rₖ` over the picked rows `fₖ`, `None` for a blank pixel
/// or a value that is not finite. `Rₖ` is the row's range over the frame's finite pixels (an angle-like row's is a half
/// turn: the largest wrapped difference), so the measure is a fraction of the frame and the one tolerance serves every
/// row. The point's own pixel measures 0 where the chart passes through it.
pub fn match_measure(
    rows: &[&Row],
    point: &Ic<f64>,
    states: &[Option<Ic<f64>>],
) -> Result<Vec<Option<f64>>, MatchError> {
    let mut wanted = Vec::with_capacity(rows.len());
    for row in rows {
        wanted
            .push(value_at(row, point).ok_or_else(|| MatchError::NoForward(row.name.to_owned()))?);
    }
    let values: Vec<Vec<Option<f64>>> = rows
        .iter()
        .map(|row| {
            states
                .iter()
                .map(|s| s.as_ref().and_then(|s| value_at(row, s)))
                .collect()
        })
        .collect();
    let ranges: Vec<f64> = rows
        .iter()
        .zip(&values)
        .map(|(row, column)| {
            if row.angle_like {
                return HALF_TURN;
            }
            let finite = column.iter().flatten();
            let (lo, hi) = finite.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &v| {
                (lo.min(v), hi.max(v))
            });
            hi - lo
        })
        .collect();
    Ok((0..states.len())
        .map(|i| {
            let mut worst = 0.0_f64;
            for k in 0..rows.len() {
                let v = values[k][i]?;
                // A row constant over the frame is matched everywhere it equals the point's value, nowhere else.
                let d = difference(rows[k], v, wanted[k]);
                let r = if ranges[k] > 0.0 {
                    d / ranges[k]
                } else if d == 0.0 {
                    0.0
                } else {
                    f64::INFINITY
                };
                worst = worst.max(r);
            }
            Some(worst)
        })
        .collect())
}

/// Whether a measure is a match at `tolerance`.
pub fn is_match(measure: Option<f64>, tolerance: f64) -> bool {
    measure.is_some_and(|m| m <= tolerance)
}
