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

/// The similarity transforms of the gauge (`dd_encode`'s group action without the mirror): each is one step of the
/// reduction `encode` runs, so none of them moves [`PlainIc::latent`] or the canonical representative
/// ([`crate::inspector::canonical`]).
impl PlainIc {
    /// Every position moved by `by`.
    pub fn translate(&mut self, by: [f64; 2]) {
        for r in &mut self.r {
            *r = [r[0] + by[0], r[1] + by[1]];
        }
    }

    /// Every velocity moved by `by`, the whole system boosted.
    pub fn boost(&mut self, by: [f64; 2]) {
        for v in &mut self.v {
            *v = [v[0] + by[0], v[1] + by[1]];
        }
    }

    /// Positions and velocities turned by `angle` radians about `about`.
    pub fn rotate(&mut self, angle: f64, about: [f64; 2]) {
        let (s, c) = libm::sincos(angle);
        for r in &mut self.r {
            let d = [r[0] - about[0], r[1] - about[1]];
            *r = [
                about[0] + c * d[0] - s * d[1],
                about[1] + s * d[0] + c * d[1],
            ];
        }
        for v in &mut self.v {
            *v = [c * v[0] - s * v[1], s * v[0] + c * v[1]];
        }
    }

    /// The similarity of factor `s > 0` about `about`: positions scale by `s`, velocities by `s^{−1/2}` (`r → λr`,
    /// `t → λ^{3/2}t`). Don't scale the velocities by `s` or `√s`: Kepler's third law is then broken and the orbit
    /// is another orbit, not the same one at another size.
    pub fn scale(&mut self, s: f64, about: [f64; 2]) {
        let k = 1.0 / libm::sqrt(s);
        for r in &mut self.r {
            *r = [
                about[0] + s * (r[0] - about[0]),
                about[1] + s * (r[1] - about[1]),
            ];
        }
        for v in &mut self.v {
            *v = [k * v[0], k * v[1]];
        }
    }

    /// The moment of inertia about the centre of mass, `Σ mₖ|rₖ − R|² / Σ mₖ`: `|ρ̃|² + |λ̃|²` once the masses sum
    /// to 1.
    pub fn inertia(&self) -> f64 {
        let (c, big) = (self.centre(), self.total_mass());
        (0..3)
            .map(|k| self.m[k] * ((self.r[k][0] - c[0]).powi(2) + (self.r[k][1] - c[1]).powi(2)))
            .sum::<f64>()
            / big
    }

    /// The speed the system's own scale gives, `I^{−1/4}`: a velocity that scales as a velocity does (`s^{−1/2}`),
    /// so a boost of a share of it reads the same at any size.
    pub fn speed_unit(&self) -> f64 {
        let i = self.inertia();
        if i > 0.0 && i.is_finite() {
            1.0 / libm::sqrt(libm::sqrt(i))
        } else {
            1.0
        }
    }

    /// The Pythagorean 3–4–5 system at rest in the Burrau convention (`kernel::burrau`, normalised: each mass its
    /// opposite side, `(5, 4, 3)/12`, the right angle at body 0).
    pub fn burrau() -> Self {
        let sys = kernel::burrau::Triple { a: 3, b: 4, c: 5 }.burrau::<f64>();
        let mut ic = Self {
            m: sys.m,
            r: sys.r,
            v: [[0.0; 2]; 3],
        };
        let c = ic.centre();
        ic.translate([-c[0], -c[1]]);
        ic
    }

    /// A random valid IC from `rng`: masses on `[0.4, 1.8]`, positions on `[−0.9, 0.9]²`, velocities on
    /// `[−0.6, 0.6]²`, redrawn while two bodies are within 0.05 of each other (a collision has no latent point).
    pub fn random(rng: &mut SplitMix) -> Self {
        loop {
            let ic = Self {
                m: std::array::from_fn(|_| rng.range(0.4, 1.8)),
                r: std::array::from_fn(|_| [rng.range(-0.9, 0.9), rng.range(-0.9, 0.9)]),
                v: std::array::from_fn(|_| [rng.range(-0.6, 0.6), rng.range(-0.6, 0.6)]),
            };
            if (0..3).all(|j| (j + 1..3).all(|k| ic.distance(j, k) > 0.05)) {
                return ic;
            }
        }
    }
}

/// SplitMix64: a seeded generator whose whole state is one `u64`, so the Inspector can hold it and a run replays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SplitMix(pub u64);

impl SplitMix {
    /// The next 64 bits.
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A uniform draw on `[lo, hi)` from the next 53 bits.
    pub fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * ((self.next_u64() >> 11) as f64 / (1u64 << 53) as f64)
    }
}
