//! Region D as a preset of the third-body plane (composition design § 8.1, § 8.4, § 8.6): the full window holding the lens
//! of D's four images, unmasked, at exact rest or at eq. 3's velocities.
//!
//! **The window** `ξ ∈ [−½, ½]`, `η ∈ [−√3/2, √3/2]` holds the lens `(|ξ| + ½)² + η² ≤ 1`; the symmetry filter, not a
//! mask, reduces it to D.
//!
//! **Eq. 3** is the papers' `ẋ₁ = ẋ₂ = +5·10⁻⁵`, `ẋ₃ = −10⁻⁴`, every `ẏ = 0`, at `G = 6.67·10⁻⁸`, equal masses 1, in the
//! papers' units. It enters as the import does: `p̂ᵢ = (mᵢ/M)·vᵢ/√(GM)`, then `C` multiplies it by `√ℓ`, so the speed
//! after `C` is not uniform over D.
//!
//! The plan is unclear here; chose, at masses other than equal, the paper masses `3mᵢ` (mean 1, the papers' scale) with
//! the same printed velocities, because eq. 3 says nothing for them and this reduces to it at equal masses.

use kernel::chart::third_body::{ell, jacobi_momentum, ThirdBody};
use kernel::decode::mass::{self, Masses};

/// `G` in the papers' units.
pub fn g_paper() -> f64 {
    6.67e-8
}

/// Eq. 3's printed velocities `(ẋ, ẏ)` of bodies 1 to 3.
pub fn eq3_velocities() -> [[f64; 2]; 3] {
    [[5e-5, 0.0], [5e-5, 0.0], [-1e-4, 0.0]]
}

/// Which velocities region D opens with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Velocities {
    /// Exact rest, `q = 0` bitwise: the default.
    Rest,
    /// Eq. 3's near-rest velocities, the second preset.
    Eq3,
}

/// Region D's preset: the masses and the velocities.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RegionD {
    /// The masses, `Σ = 1`.
    pub m: [f64; 3],
    /// The velocities.
    pub velocities: Velocities,
}

impl RegionD {
    /// Equal masses at `velocities`.
    pub fn equal(velocities: Velocities) -> Self {
        let t = 1.0 / 3.0;
        RegionD {
            m: [t, t, t],
            velocities,
        }
    }

    fn masses(&self) -> Masses<f64> {
        mass::from_masses(self.m)
    }

    /// The velocities in the papers' units: eq. 3's printed values, or 0.
    pub fn paper_velocities(&self) -> [[f64; 2]; 3] {
        match self.velocities {
            Velocities::Rest => [[0.0; 2]; 3],
            Velocities::Eq3 => eq3_velocities(),
        }
    }

    /// The import's unit momenta `p̂ᵢ = mᵢ·vᵢ/√(3G)` (paper masses `3mᵢ`, total 3).
    fn unit_momenta(&self) -> [[f64; 2]; 3] {
        let speed = (3.0 * g_paper()).sqrt();
        let v = self.paper_velocities();
        std::array::from_fn(|i| v[i].map(|x| self.m[i] * x / speed))
    }

    /// `q̄`, the Jacobi momentum block: all `+0` at rest.
    pub fn q_bar(&self) -> [f64; 4] {
        match self.velocities {
            Velocities::Rest => [0.0; 4],
            Velocities::Eq3 => jacobi_momentum(&self.masses(), self.unit_momenta()),
        }
    }

    /// The velocities in the papers' units that `q̄` stands for, read back from it.
    pub fn velocities_from_q(&self, q: [f64; 4]) -> [[f64; 2]; 3] {
        let m = self.masses();
        let p = kernel::decode::momentum::to_particles(&m, [q[0], q[1]], [q[2], q[3]]);
        let speed = (3.0 * g_paper()).sqrt();
        std::array::from_fn(|i| p[i].map(|x| x * speed / self.m[i]))
    }

    /// The chart: the third-body plane over the window of the module's note.
    pub fn chart(&self) -> ThirdBody<f64> {
        ThirdBody {
            m: self.m,
            q: self.q_bar(),
            centre: [0.0, 0.0],
            half: [0.5, 3f64.sqrt() / 2.0],
        }
    }

    /// `√(ℓ_max/ℓ_min)` over D's corners `(0, 0)`, `(½, 0)`, `(0, √3/2)`: the factor by which eq. 3's speed after `C`
    /// varies across D.
    pub fn speed_spread(&self) -> f64 {
        let m = self.masses();
        let l = [(0.0, 0.0), (0.5, 0.0), (0.0, 3f64.sqrt() / 2.0)].map(|(x, y)| ell(&m, x, y));
        let (lo, hi) = l
            .iter()
            .fold((f64::MAX, 0.0f64), |(a, b), &x| (a.min(x), b.max(x)));
        (hi / lo).sqrt()
    }

    /// The preset's statement, shown beside it.
    pub fn statement(&self) -> String {
        match self.velocities {
            Velocities::Rest => "Region D at exact rest: q = 0 at every pixel.".to_owned(),
            Velocities::Eq3 => format!(
                "Region D at Agekyan & Anosova's eq. 3 velocities: near rest, not exact rest. The decode's rescale makes the \
                 speed after canonicalising vary by {:.0}% across D at equal masses (I = 1), so it is not a uniform start.",
                (self.speed_spread() - 1.0) * 100.0
            ),
        }
    }
}
