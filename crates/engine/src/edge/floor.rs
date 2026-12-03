//! The clamp below the floor, as the evaluator draws it: a pixel whose `(L_z, K*)` has `K* ≤ 0` below the spin's floor
//! `L_z²/2I` shows the rigid rotation at its own spin, a system that is integrated and not counted.
//!
//! The construction's infeasible arm already builds those momenta (`a = 0`, no sheet input), so a drawn pixel is that
//! decode with the tag cleared; this module reads the region ([`super::clamp::region`]), clears the tag only there and
//! reports the drawn system's own energy. Lookups and the lock never see it: [`Drawn::lockable`] is false, and the
//! kernel's `validate` and `engine::lock::validate` keep refusing the pair. Don't clear the tag where `K* > 0`: that
//! is the unfold's edge, a different system.

use super::clamp::{region, Floor, Region};
use super::{Count, Kind, Resolved, Sheet};
use kernel::decode::descriptor::potential;
use kernel::decode::{Decoded, Degenerate};

/// What the Inspector and the hover say of a clamped pixel.
pub const FLAG: &str = "clamped to the floor";

/// A pixel after the clamp below the floor has looked at it.
#[derive(Clone, Debug, PartialEq)]
pub struct Drawn {
    /// The decode; its infeasible tag cleared where the pixel is drawn.
    pub decoded: Decoded<f64>,
    /// How the pixel counts and which kind acted.
    pub resolved: Resolved,
    /// The drawn system's own energy, present only where the clamp drew the pixel.
    pub floor: Option<Floor>,
}

impl Drawn {
    /// Whether a click or re-centre here may lock: never on a drawn pixel, whose `E' = U + L_z²/2I` is not the row's
    /// `E`.
    pub fn lockable(&self) -> bool {
        self.floor.is_none()
    }

    /// The Inspector's and hover's flag: [`FLAG`] on a drawn pixel.
    pub fn flag(&self) -> Option<&'static str> {
        self.floor.map(|_| FLAG)
    }
}

/// Where the pixel's spin comes from, which decides whose edge a pixel past `L_max` with `K* > 0` is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spin {
    /// `L_z` is a coordinate of the chart: past `L_max` is the spin edge, which unfolds, so only `K* ≤ 0` is drawn here.
    Axis,
    /// `L_z` is held (a tilt into it, or a held-`L_z` chart): the spin edge's kinds never act on a hidden coordinate, so
    /// every cell below the floor `L_z²/2I` is drawn here, `K*` of either sign.
    Held,
}

/// The moment of inertia `Σ mᵢ|rᵢ|²` of the decoded state (the canonical gauge puts the centre of mass at the origin).
fn inertia(d: &Decoded<f64>) -> f64 {
    (0..3)
        .map(|i| d.ic.m[i] * (d.ic.r[i][0] * d.ic.r[i][0] + d.ic.r[i][1] * d.ic.r[i][1]))
        .sum()
}

/// The pixel at chart point `at`, decoded as `decoded` at the targets `(lz, k_star)`, after the clamp below the floor.
/// A pixel the construction built (no infeasible tag), or on a spin [`Spin::Axis`] one past `L_max` with `K* > 0`,
/// comes back as it was, as does a pixel whose `L_z` or `K*` is not finite (no system to draw).
pub fn draw(decoded: Decoded<f64>, at: [f64; 2], lz: f64, k_star: f64, spin: Spin) -> Drawn {
    let own = Drawn {
        resolved: Resolved::own(at),
        floor: None,
        decoded,
    };
    if decoded.degenerate != Some(Degenerate::InvariantInfeasible)
        || !lz.is_finite()
        || !k_star.is_finite()
    {
        return own;
    }
    let i = inertia(&decoded);
    // The tag is decided with `I = 1` exactly (the canonical gauge), so the region is too: the recomputed `I` is `1 ± ulp`
    // and would split a pixel on the floor from the construction's own branch. Only `E'` reads the decoded `I`.
    let drawn = match region(1.0, k_star, lz) {
        Region::Floor | Region::Rest => true,
        Region::Unfold => spin == Spin::Held,
        Region::Feasible => false,
    };
    if !drawn {
        return own;
    }
    let e_prime = potential(&decoded.ic) + lz * lz / (2.0 * i);
    Drawn {
        floor: Some(Floor {
            e_prime,
            unbound: e_prime >= 0.0,
        }),
        resolved: Resolved {
            at,
            sheet: Sheet::One,
            applied: Some(Kind::Clamp),
            count: Count::Clamped,
        },
        decoded: Decoded {
            degenerate: None,
            ..decoded
        },
    }
}

/// The share of `drawn` that is clamped, and of those the share whose drawn system has `E' ≥ 0`: `(clamped, unbound)`
/// as counts, for the test output's report.
pub fn share(drawn: &[Drawn]) -> (usize, usize) {
    let clamped = drawn.iter().filter(|d| d.floor.is_some()).count();
    let unbound = drawn
        .iter()
        .filter(|d| d.floor.is_some_and(|f| f.unbound))
        .count();
    (clamped, unbound)
}
