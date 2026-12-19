//! `sea_fraction(eps)`: the share of a view's deepest footprints that no depth resolves at `eps` (refinement policy
//! § 5.1), and its sparse estimator, computable before any descent.
//!
//! **The full fraction** ([`sea_fraction`]) is the footprint-spread CDF read at `eps`: the share of footprints whose
//! `ensemble_spread` exceeds it, a NaN spread counting as sea. Its value says which regime a slice is in: a fraction
//! in the gap (almost nothing over `eps`) is a field refinement can finish; one in the bulk is a sea the tolerance
//! cuts through, where the best order is breadth-first.
//!
//! **The estimator** ([`estimate`]) reads `k` footprints of the deepest level at the Halton (2, 3) points of the view's
//! square instead of all of them: the `b`-th estimate the points `b·k .. (b + 1)·k`. It needs `k` footprints marched
//! at the deepest level and no tree. The points are deterministic, so nothing bounds the error in general: a field can
//! be sea on every cell the points miss and calm on every cell they hit. `√(p(1 − p)/k)`, `p` the full fraction, is a
//! random sample's standard error, a scale to compare the error against, not a bound on it.

use crate::field::ensemble::halton;

/// Whether a footprint of spread `spread` is sea at `eps`. Don't drop the NaN test: a NaN spread is a footprint no
/// depth resolves, and `>` would read it resolved.
pub fn is_sea(spread: f64, eps: f64) -> bool {
    spread.is_nan() || spread > eps
}

/// The share of `spreads` that are sea at `eps` ([`is_sea`]); NaN with no spread.
pub fn sea_fraction(spreads: impl IntoIterator<Item = f64>, eps: f64) -> f64 {
    let (mut sea, mut all) = (0usize, 0usize);
    for s in spreads {
        all += 1;
        sea += usize::from(is_sea(s, eps));
    }
    if all == 0 {
        f64::NAN
    } else {
        sea as f64 / all as f64
    }
}

/// The `b`-th estimate's points of the unit square: Halton (2, 3) points `b·k .. (b + 1)·k`.
pub fn points(k: usize, b: usize) -> Vec<[f64; 2]> {
    (b * k..(b + 1) * k).map(|i| halton(i as u32)).collect()
}

/// A sparse estimate of `sea_fraction(eps)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Estimate {
    /// The share of the `k` footprints read that are sea.
    pub fraction: f64,
    /// The footprints read.
    pub k: usize,
}

impl Estimate {
    /// A random sample's standard error at fraction `p`, `√(p(1 − p)/k)`: a scale to compare the estimate's error
    /// against, not a bound on it.
    pub fn sigma(&self, p: f64) -> f64 {
        libm::sqrt(p * (1.0 - p) / self.k.max(1) as f64)
    }

    /// The regime the estimate names.
    pub fn regime(&self) -> Regime {
        Regime::of(self.fraction)
    }
}

/// The `b`-th estimate of `sea_fraction(eps)` from `k` footprints, `spread_at(u, v)` the `ensemble_spread` of the
/// deepest footprint holding the point `(u, v)` of the unit square.
pub fn estimate(k: usize, b: usize, eps: f64, spread_at: impl FnMut([f64; 2]) -> f64) -> Estimate {
    Estimate {
        fraction: sea_fraction(points(k, b).into_iter().map(spread_at), eps),
        k,
    }
}

/// Where a sea fraction puts the threshold: in a gap of the spread CDF, in its bulk, or between.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Regime {
    /// Under `0.005`: almost every footprint resolves; refinement can finish the field.
    Gap,
    /// From `0.005` to `0.05`.
    Between,
    /// Over `0.05`: the tolerance cuts the bulk; breadth-first is the best order.
    Bulk,
}

impl Regime {
    /// The plan is unclear on the regimes' edges; chose 0.005 and 0.05, a decade apart about a sea of 1 in 60. A NaN fraction
    /// (no footprints) reads `Between`.
    pub fn of(fraction: f64) -> Self {
        if fraction < 0.005 {
            Self::Gap
        } else if fraction > 0.05 {
            Self::Bulk
        } else {
            Self::Between
        }
    }

    /// The regime's name as the readout says it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Gap => "gap",
            Self::Between => "between",
            Self::Bulk => "bulk",
        }
    }
}
