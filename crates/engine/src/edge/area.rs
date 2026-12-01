//! How a resolved pixel counts in the area statistics, and what the debug view says it is.
//!
//! The order is the decoder contract's (Part 3, "Area statistics past `[0,1]²`"): a blank pixel is the domain's end;
//! a repeat or a clamped pixel is outside its primary range and not counted; a saturated pixel is counted only where
//! its system is not shown inside the square; an unfold sheet inside its period and an affine continuation are
//! counted. Then layer 2 (`valid`) separates a counted system from a forbidden one. A pixel inside the square that no
//! edge acted on counts exactly as `kernel::chart::energy::count` counts it.
//!
//! The plan is unclear here; chose that no saturate edge declares its systems shown inside the square (the caller
//! passes `shown_inside` per edge, `false` for every registry row), because a saturate squash starts where the
//! formula leaves the square, so the band past it is never inside.

use super::{Count, Kind, Resolved, Sheet};
use kernel::chart::burrau_acute::nu_of;
use kernel::chart::energy::Count as Area;
use kernel::chart::BurrauThetaDeltaM;

/// The area-statistic count of the pixel `r`. `shown_inside`: the edge declares a saturated pixel's system shown
/// inside the square. `valid`: layers 2 and 3 accept the state the kinds gave (a drawn pixel's layer 2 is
/// [`delta_m_valid`] under [`Layer2::Drawn`]). The classification's step 4, a `Φ` that fails where layer 2 accepts, is
/// the domain's end: the caller maps it to a blank [`Resolved`] before calling, `valid` cannot carry it.
pub fn count(r: &Resolved, shown_inside: bool, valid: bool) -> Area {
    match r.count {
        Count::Blank => Area::DomainEnd,
        Count::Repeat | Count::Clamped => Area::NotCounted,
        Count::Saturated if shown_inside => Area::NotCounted,
        Count::Saturated | Count::System => {
            if valid {
                Area::System
            } else {
                Area::Forbidden
            }
        }
    }
}

/// Which layer 2 reads a state: a lookup or a lock, or a pixel the chart draws past an edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer2 {
    /// Binds as written: `θ ∈ (0, π/4]` and `ν ∈ (0, 1)`.
    Lookup,
    /// A drawn extension: only the constraints that make the state a system (each mass positive and finite). The
    /// chart's own range is the primary range's, which the edge's kind extends past; don't apply the lookup's range
    /// here, or every affine pixel past `θ = π/4` or `θ = 0` reads as forbidden.
    Drawn,
}

/// Layer 2 on the δm strip at `(u, v)` under `layer`.
pub fn delta_m_valid(chart: &BurrauThetaDeltaM<f64>, u: f64, v: f64, layer: Layer2) -> bool {
    let theta = chart.theta::<f64>(u);
    let m = chart.masses::<f64>(u, v);
    let masses = m.iter().all(|x| x.is_finite() && *x > 0.0);
    match layer {
        Layer2::Drawn => theta.is_finite() && masses,
        Layer2::Lookup => {
            let nu = nu_of(theta);
            masses && theta > 0.0 && theta <= core::f64::consts::FRAC_PI_4 && nu > 0.0 && nu < 1.0
        }
    }
}

/// What the debug view shows at one pixel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PixelKind {
    /// No kind acted: the pixel is its own system.
    Own,
    /// A kind acted and the pixel shows the kind on this sheet.
    Acted(Kind, Sheet),
}

/// The per-pixel kind the debug view reports and the optional overlay marks.
pub fn pixel_kind(r: &Resolved) -> PixelKind {
    match r.applied {
        None => PixelKind::Own,
        Some(k) => PixelKind::Acted(k, r.sheet),
    }
}
