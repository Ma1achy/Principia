//! The Šuvakov plane as a preset (composition design, the `SuvakovPlane` row): the quadrant `p₁, p₂ ≥ 0` at a middle mass
//! `m₃`, the one quadrant the symmetries leave (time reversal and the two mirrors), over the square that bounds the
//! bound disc `|v| < bound_radius(m₃)`.

use kernel::chart::suvakov_plane::{bound_radius, SuvakovPlane};

/// The eight middle masses of the atlas, equal masses among them.
pub fn m3_values() -> [f64; 8] {
    [0.5, 0.75, 1.0, 2.0, 4.0, 5.0, 8.0, 10.0]
}

/// A marked velocity of the plane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Landmark {
    /// What it is.
    pub name: &'static str,
    /// Its velocity `(p₁, p₂)`.
    pub p: [f64; 2],
}

/// The preset at middle mass `m3`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SuvakovPreset {
    /// The middle body's mass, in units of the outer bodies'.
    pub m3: f64,
}

impl SuvakovPreset {
    /// Equal masses.
    pub fn equal() -> Self {
        SuvakovPreset { m3: 1.0 }
    }

    /// The window `(p₁, p₂) ∈ [0, r]²`, `r = bound_radius(m₃)`: `(centre, half)`.
    pub fn window(&self) -> ([f64; 2], [f64; 2]) {
        let h = bound_radius(self.m3) / 2.0;
        ([h, h], [h, h])
    }

    /// The chart over the window.
    pub fn chart(&self) -> SuvakovPlane<f64> {
        let (centre, half) = self.window();
        SuvakovPlane {
            m3: self.m3,
            centre,
            half,
        }
    }

    /// The window's `(u, v)` of the velocity `p`: the inverse of [`SuvakovPlane::point`].
    pub fn uv_of(&self, p: [f64; 2]) -> [f64; 2] {
        let (centre, half) = self.window();
        [
            (p[0] - centre[0]) / (2.0 * half[0]) + 0.5,
            (p[1] - centre[1]) / (2.0 * half[1]) + 0.5,
        ]
    }

    /// The landmarks the overlay marks: the rest start at the origin (a triple collision), and at equal masses
    /// the three orbits printed in Table I of Šuvakov & Dmitrašinović 2013 (Phys. Rev. Lett. 110, 114301).
    pub fn landmarks(&self) -> Vec<Landmark> {
        let mut out = vec![Landmark {
            name: "rest: triple collision",
            p: [0.0, 0.0],
        }];
        if self.m3 == 1.0 {
            out.extend([
                Landmark {
                    name: "butterfly I",
                    p: [0.30689, 0.12551],
                },
                Landmark {
                    name: "moth I",
                    p: [0.46444, 0.39606],
                },
                Landmark {
                    name: "yin-yang I",
                    p: [0.51394, 0.30474],
                },
            ]);
        }
        out
    }

    /// The radius `r` of the bound disc `|p| < r`, the energy `E = 0` at its edge.
    pub fn radius(&self) -> f64 {
        bound_radius(self.m3)
    }

    /// The bound disc's edge `E = 0` in the window's `(u, v)`, `n + 1` points over the quadrant.
    pub fn bound_edge(&self, n: usize) -> Vec<[f64; 2]> {
        self.circle(bound_radius(self.m3), n)
    }

    /// The quadrant arc of radius `r` about the origin in the window's `(u, v)`, `n + 1` points.
    pub fn circle(&self, r: f64, n: usize) -> Vec<[f64; 2]> {
        (0..=n)
            .map(|k| {
                let a = core::f64::consts::FRAC_PI_2 * k as f64 / n as f64;
                self.uv_of([r * libm::cos(a), r * libm::sin(a)])
            })
            .collect()
    }

    /// The preset's statement, shown beside it.
    pub fn statement(&self) -> String {
        format!(
            "Šuvakov plane at middle mass {}: bodies at (−1, 0), (0, 0), (1, 0), outer velocities (p₁, p₂), middle −2(p₁, p₂)/m₃ \
             so that the total momentum is zero; the window is the quadrant holding the bound disc.",
            self.m3
        )
    }
}
