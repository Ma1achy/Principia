//! The collinear-perpendicular Jacobi plane's preset (design `principia_chart_composition.md` § 3.2, "BHH collinear-
//! perpendicular Jacobi"): the chart of `kernel::chart::jacobi_ac` over the window of Janković, Dmitrašinović & Šuvakov
//! 2020 (Comput. Phys. Commun. 250, 107052), Figs. 7 and 8, p. 9: `a ∈ [0.10, 0.29]`, `c ∈ [−2.9, −1.1]` at `L = 0.9`.
//!
//! The paper scans the same window at `L = 0.8, 0.85, 0.9, 0.935549`; the preset takes `L = 0.9` and the others are the
//! chart's hidden coordinate, the slice's.

use crate::contract::sim_config::Window;
use kernel::chart::JacobiAc;
use ledger::constants::{
    JACOBI_AC_A_COLLISION, JACOBI_AC_A_MAX, JACOBI_AC_A_MIDPOINT, JACOBI_AC_A_MIN, JACOBI_AC_C_MAX,
    JACOBI_AC_C_MIN, JACOBI_AC_HOME_L,
};
use render::lines::model::{ContourSet, Levels, LineRef, ReadAt, SCREEN_CONTOUR};

/// The paper's `L` at the preset's home.
pub const HOME_L: f64 = JACOBI_AC_HOME_L.number();
/// The window's `a` range.
pub const A_RANGE: [f64; 2] = [JACOBI_AC_A_MIN.number(), JACOBI_AC_A_MAX.number()];
/// The window's `c` range.
pub const C_RANGE: [f64; 2] = [JACOBI_AC_C_MIN.number(), JACOBI_AC_C_MAX.number()];

/// The `a` where a body sits at the midpoint of the other two: `1/√3`.
pub const A_MIDPOINT: f64 = JACOBI_AC_A_MIDPOINT.number();
/// The `a` where two bodies meet: `√3`.
pub const A_COLLISION: f64 = JACOBI_AC_A_COLLISION.number();

/// A landmark of the plane: a vertical line `a = const`, drawn through the line engine's overlay pass.
#[derive(Clone, Debug, PartialEq)]
pub struct Landmark {
    pub name: &'static str,
    /// The line's ends in the figure's unit `(s, t)`, `s` across the window, `t` up it.
    pub ends: [[f64; 2]; 2],
}

/// The preset: the paper's `L`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct JacobiAcPreset {
    /// The paper's `L = ac + bd` at `b = 1`.
    pub l: f64,
}

impl JacobiAcPreset {
    /// The home preset, `L = 0.9`.
    pub fn home() -> Self {
        JacobiAcPreset { l: HOME_L }
    }

    /// The chart over the window of the module's note.
    pub fn chart(&self) -> JacobiAc<f64> {
        let mid = |r: [f64; 2]| 0.5 * (r[0] + r[1]);
        let half = |r: [f64; 2]| 0.5 * (r[1] - r[0]);
        JacobiAc {
            l: self.l,
            centre: [mid(A_RANGE), mid(C_RANGE)],
            half: [half(A_RANGE), half(C_RANGE)],
        }
    }

    /// The landmark lines the view `window` (over the chart's `(u, v)`) contains: those whose `a` falls inside it.
    pub fn landmarks(&self, window: &Window) -> Vec<Landmark> {
        let chart = self.chart();
        let u_of = |a: f64| 0.5 + (a - chart.centre[0]) / (2.0 * chart.half[0]);
        [
            ("a body at the others' midpoint", A_MIDPOINT),
            ("a body meets another", A_COLLISION),
        ]
        .into_iter()
        .filter_map(|(name, a)| {
            let s = (u_of(a) - (window.centre[0] - window.half[0])) / (2.0 * window.half[0]);
            (0.0..=1.0).contains(&s).then_some(Landmark {
                name,
                ends: [[s, 0.0], [s, 1.0]],
            })
        })
        .collect()
    }

    /// The contour sets the plane carries: the `E = 0` curve, which splits bound starts from unbound, over the field's
    /// own starting energy; the landmark lines are [`Self::landmarks`].
    pub fn contours(&self) -> Vec<ContourSet> {
        vec![ContourSet {
            name: "E = 0".to_owned(),
            visible: true,
            expr: "E".to_owned(),
            read_at: ReadAt::StartingState,
            levels: Levels::List(vec![0.0]),
            log_spacing: false,
            follow_view: true,
            line: LineRef::named(SCREEN_CONTOUR),
        }]
    }

    /// The preset's statement: what the axes' values mean, since the paper's scale is not the decode's.
    pub fn statement(&self) -> String {
        format!(
            "The paper's (a, c) at b = 1 and L = {}: equal masses, collinear start, velocities perpendicular to the \
             line. The decode rescales to I = 1, so the state's own L and E differ; L²|E|/M⁵ is the invariant.",
            self.l
        )
    }
}
