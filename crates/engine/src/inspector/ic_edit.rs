//! The Inspector's editable IC: three bodies as plain numbers, the way pane 1 draws and edits them, and the encode they
//! reach the chart through.
//!
//! **The centre-of-mass frame is always on.** An edit may leave a net momentum (drag one velocity and `Σ mᵢvᵢ` is no
//! longer zero): the state keeps its lab-frame velocities, [`PlainIc::v_com`] is that boost as a vector of its own, and
//! each body's velocity is the boost plus its centre-of-mass-frame residual ([`PlainIc::residual`]). What encode is
//! given is the residual: [`PlainIc::com_frame`] builds the canonical `(m, r, p)` with `p = m·(v − v_com)`, so `Σp = 0`
//! to round-off before `kernel::canon` runs. Don't hand encode `p = m·v` and lean on `kernel::canon`'s boost step
//! instead: it would take the right boost out, but the state pane 1 and the popover read would no longer be the state
//! encode saw, and the two could not be compared.
//!
//! **Masses are ratios.** The popover edits masses in any unit; encode wants `Σm = 1` (`kernel::canon`'s
//! precondition), so [`PlainIc::com_frame`] divides by the total. Velocities and positions are read as given: the scale
//! and the rotation are gauge, which encode removes.

use kernel::decode::{decode, Ic, Latent as KLatent};
use kernel::encode::encode;
use kernel::generated::links::Defaults;

use crate::contract::sim_config::Latent;

/// Three bodies, `(m, r, v)`, in any frame, any scale, off every slice.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlainIc {
    /// The masses, positive, in any unit.
    pub m: [f64; 3],
    /// The positions.
    pub r: [[f64; 2]; 3],
    /// The velocities, as edited: net momentum allowed.
    pub v: [[f64; 2]; 3],
}

impl PlainIc {
    /// The IC `z` decodes to, under the default links: the canonical gauge, `Σm = 1`, the centre of mass at rest at the
    /// origin, so [`PlainIc::v_com`] of it is 0 to round-off.
    pub fn of_latent(z: &Latent) -> Self {
        let ic = decode::<Defaults, f64>(&KLatent::new(*z)).ic;
        Self {
            m: ic.m,
            r: ic.r,
            v: std::array::from_fn(|k| ic.p[k].map(|p| p / ic.m[k])),
        }
    }

    /// `Σ mᵢ`.
    pub fn total_mass(&self) -> f64 {
        self.m.iter().sum()
    }

    /// The centre of mass, `Σ mᵢrᵢ / Σ mᵢ`.
    pub fn centre(&self) -> [f64; 2] {
        let big = self.total_mass();
        std::array::from_fn(|c| (0..3).map(|k| self.m[k] * self.r[k][c]).sum::<f64>() / big)
    }

    /// The centre of mass's velocity, the boost the centre-of-mass frame removes: `Σ mᵢvᵢ / Σ mᵢ` (mass-weighted: an
    /// unweighted mean is another frame, where `Σp ≠ 0`).
    pub fn v_com(&self) -> [f64; 2] {
        let big = self.total_mass();
        std::array::from_fn(|c| (0..3).map(|k| self.m[k] * self.v[k][c]).sum::<f64>() / big)
    }

    /// Body `k`'s velocity in the centre-of-mass frame, `vₖ − v_com`: what is left of its velocity once the boost is
    /// taken out, so `vₖ = v_com + residual(k)`.
    pub fn residual(&self, k: usize) -> [f64; 2] {
        let c = self.v_com();
        [self.v[k][0] - c[0], self.v[k][1] - c[1]]
    }

    /// Body `k`'s momentum in the centre-of-mass frame, `mₖ(vₖ − v_com)`, in the masses' own unit.
    pub fn momentum(&self, k: usize) -> [f64; 2] {
        self.residual(k).map(|v| self.m[k] * v)
    }

    /// The distance between bodies `j` and `k`.
    pub fn distance(&self, j: usize, k: usize) -> f64 {
        libm::hypot(self.r[j][0] - self.r[k][0], self.r[j][1] - self.r[k][1])
    }

    /// Body `k`'s share of the total momentum, `‖pₖ‖ / Σⱼ‖pⱼ‖` (the three sum to 1; 0 where nothing moves).
    pub fn share_p(&self, k: usize) -> f64 {
        let norm = |j: usize| libm::hypot(self.momentum(j)[0], self.momentum(j)[1]);
        let total: f64 = (0..3).map(norm).sum();
        if total > 0.0 {
            norm(k) / total
        } else {
            0.0
        }
    }

    /// Body `k`'s angular momentum about the centre of mass, `mₖ (rₖ − R) × (vₖ − v_com)` (out of the plane, `G = 1`).
    pub fn angular_momentum(&self, k: usize) -> f64 {
        let (c, p) = (self.centre(), self.momentum(k));
        (self.r[k][0] - c[0]) * p[1] - (self.r[k][1] - c[1]) * p[0]
    }

    /// The total angular momentum, `Σ Lₖ`.
    pub fn l_z(&self) -> f64 {
        (0..3).map(|k| self.angular_momentum(k)).sum()
    }

    /// Body `k`'s share of `L`, `Lₖ / L`: signed, and they sum to 1; 0 where `L` is 0.
    pub fn share_l(&self, k: usize) -> f64 {
        let l = self.l_z();
        if l.abs() > 0.0 {
            self.angular_momentum(k) / l
        } else {
            0.0
        }
    }

    /// Body `k`'s energy, its kinetic energy in the centre-of-mass frame plus half of each pair's potential it is in
    /// (`G = 1`): the three sum to the total `E`.
    pub fn energy_of(&self, k: usize) -> f64 {
        let p = self.momentum(k);
        let kinetic = 0.5 * (p[0] * p[0] + p[1] * p[1]) / self.m[k];
        let potential: f64 = (0..3)
            .filter(|&j| j != k)
            .map(|j| -0.5 * self.m[j] * self.m[k] / self.distance(j, k))
            .sum();
        kinetic + potential
    }

    /// The total energy `E`, `Σ Eₖ`.
    pub fn energy(&self) -> f64 {
        (0..3).map(|k| self.energy_of(k)).sum()
    }

    /// Body `k`'s share of `E`, `Eₖ / E`; 0 where `E` is 0.
    pub fn share_e(&self, k: usize) -> f64 {
        let e = self.energy();
        if e.abs() > 0.0 {
            self.energy_of(k) / e
        } else {
            0.0
        }
    }

    /// The state encode is given (the module's note): `Σm = 1` by the total, `p = m·(v − v_com)`, so `Σp = 0`.
    /// `None` where a mass is not positive and finite or a coordinate is not finite.
    pub fn com_frame(&self) -> Option<Ic<f64>> {
        let finite = self.m.iter().all(|m| m.is_finite() && *m > 0.0)
            && self
                .r
                .iter()
                .chain(&self.v)
                .flatten()
                .all(|x| x.is_finite());
        if !finite {
            return None;
        }
        let (big, boost) = (self.total_mass(), self.v_com());
        let m = self.m.map(|m| m / big);
        Some(Ic {
            m,
            r: self.r,
            p: std::array::from_fn(|k| [0, 1].map(|c| m[k] * (self.v[k][c] - boost[c]))),
        })
    }

    /// The IC's latent point, `z`: encode of [`PlainIc::com_frame`] under the default links. `None` where there is no
    /// such state or encode returned a non-finite control (the bodies coincide).
    pub fn latent(&self) -> Option<Latent> {
        let z = encode::<Defaults, f64>(&self.com_frame()?).z.z;
        z.iter().all(|x| x.is_finite()).then_some(z)
    }
}
