//! The Mikkola–Hietarinta preset (design `principia_chart_composition.md` § 3.2, "Mikkola–Hietarinta `(R, θ)`"): the
//! chart of `kernel::chart::mikkola_hietarinta` over the paper's grid, `R ∈ (0, 5/2)` and `θ ∈ (0, π)`, at equal masses.
//!
//! **The window** is the paper's (their eq. 7): the grid's midpoints `R = (ν − ½)·0.025` and `θ = (μ − ½)°` lie strictly
//! inside it, so the window's own edges `R = 0, 5/2` and `θ = 0, π` are never sampled at the paper's resolution.
//!
//! **The run.** Every orbit of the collinear problem has repeated exact binary collisions, and no occupant of the
//! kernel passes one (the chart's note), so a march of this chart under a positive `r_coll` ends at the first binary
//! encounter and under `r_coll = 0` fails or runs out of budget there. [`MikkolaHietarintaPreset::marchable`] is the
//! refusal a front end reads before it shows a field.
//!
//! The plan is unclear here; chose, at masses other than equal, the same plane point at those masses, because the paper
//! is at equal masses and the construction is defined at any.

use kernel::chart::MikkolaHietarinta;

/// The preset's masses.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MikkolaHietarintaPreset {
    /// The masses, `Σ = 1`.
    pub m: [f64; 3],
}

impl MikkolaHietarintaPreset {
    /// Equal masses, the paper's.
    pub fn equal() -> Self {
        let t = 1.0 / 3.0;
        MikkolaHietarintaPreset { m: [t, t, t] }
    }

    /// The chart over the paper's grid: `R` along the horizontal axis, `θ` up the vertical.
    pub fn chart(&self) -> MikkolaHietarinta<f64> {
        MikkolaHietarinta {
            m: self.m,
            centre: [1.25, std::f64::consts::FRAC_PI_2],
            half: [1.25, std::f64::consts::FRAC_PI_2],
        }
    }

    /// Whether the field may march this chart: no, until a regularised occupant passes an exact collinear binary
    /// collision. The text is what a front end shows in place of the picture.
    pub fn marchable(&self) -> Result<(), &'static str> {
        Err(
            "every start of this chart meets repeated exact binary collisions, and no occupant passes one: Heggie and \
             Aarseth–Zare fail at the first, logH spends its step budget there",
        )
    }

    /// The preset's statement: the paper's conversion and the window.
    pub fn statement(&self) -> String {
        "Mikkola & Hietarinta 1989 (CeMDA 46, 1), eqs. 5 to 7: the collinear problem started with the middle body \
         midway, R from each outer body, at the energy −1 their units give, the momenta at the polar angle θ; the \
         energy is a unit conversion, each pixel rescaled by C."
            .to_owned()
    }
}
