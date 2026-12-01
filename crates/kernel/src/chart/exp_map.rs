//! `ExpMap<Target>`: chart_reference §3.3's exponential map on any 2-sphere in the state, the sphere's point lifted
//! into the state by a [`SphereTarget`] (composition § 5.2). The map is [`shape_sphere::exponential`], one source for
//! every target, so [`Shape`]'s bits are the shape sphere's own.
//!
//! - [`Shape`]: the point is the shape vector `n̂`; nothing is lifted.
//! - [`Momentum`]: at fixed configuration and masses, `{L_z = L*, K = K*}` is `v = (L*/I)·J r + a·w`,
//!   `a = √(2K* − L*²/I)`, `w` a unit vector of the 3-space of centre-of-mass velocities orthogonal to `J r`
//!   in `⟨·,·⟩_m`. In the weighted Jacobi coordinates `z = (√μ_ρ ρ, √μ_λ λ) ∈ ℂ²`, where `⟨·,·⟩_m` is the Euclidean
//!   product and `J` is multiplication by `i`, the frame is `(z, u, i·u)/√I` with `u = (−z̄₂, z̄₁)`: `z` is the seed
//!   `r/√I`, and `u`, `i·u` span the complex line orthogonal to `z`. Each is orthogonal to `i·z` and to the others,
//!   all three have norm `√I`, and the frame is smooth in `r` for `I > 0`, so no configuration turns it through a seam.
//! - [`Mass`]: `n = (√m₀, √m₁, √m₂)`, `mᵢ = nᵢ²`. The octant `nᵢ > 0` is the simplex; the sphere's map leaves it.
//!
//! **Mass pixels.** A pixel is a mass set only where `r < π`, the map being one-to-one there, and every `mᵢ ≥ ε_m`
//! (the simplex narrowed by the buffer). Any other pixel is [`MassPoint::Blank`]: past `r = π` the formula repeats
//! points already inside, which would give one mass set twice. The plan is unclear here; chose blank for a pixel past
//! the octant's edge, and no remap of the masses by the buffer, because the per-edge kinds are not built and
//! blank-and-uncounted is the one rule that can't double-count; the edge layer replaces the kind.
//!
//! **The inverse** is the logarithm: `r = atan2(‖t‖, n·n₀)`, `t = n − (n·n₀)n₀`, `d = (r/‖t‖)·t`, `(u, v)` from
//! `d·e₁`, `d·e₂`. It reads `atan2` of the tangent part, never `acos(n·n₀)`, which loses all of `r` below about 10⁻⁸.
//! It is exact on the cap `r < π`; at `r = π` the direction is undefined.

use spirv_std::num_traits::Float;

use super::shape_sphere::exponential;
use crate::real::Real;

/// What lies on a 2-sphere in the state: how a sphere point becomes a state block, and back.
pub trait SphereTarget<F> {
    /// The state block a sphere point stands for.
    type Out;

    /// The block at the sphere point `n`, reached by the exponential map at radius `r`.
    fn lift(&self, n: [F; 3], r: F) -> Self::Out;

    /// The sphere point of a block, `None` for a blank.
    fn lower(&self, out: &Self::Out) -> Option<[F; 3]>;
}

/// The exponential map about the orthonormal frame `(n0, e1, e2)` with extent `scale`, onto the target's sphere.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExpMap<F, T> {
    /// The centre.
    pub n0: [F; 3],
    /// The horizontal tangent direction.
    pub e1: [F; 3],
    /// The vertical tangent direction.
    pub e2: [F; 3],
    /// The angle from the centre to the middle of an edge of `[0,1]²`.
    pub scale: F,
    /// The sphere's lift into the state.
    pub target: T,
}

fn dot<F: Float>(a: [F; 3], b: [F; 3]) -> F {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

impl<F: Float + Real, T: SphereTarget<F>> ExpMap<F, T> {
    /// The sphere point at `(u, v)` and its radius `r = ‖d‖`.
    pub fn point(&self, u: F, v: F) -> ([F; 3], F) {
        let n = exponential(self.n0, self.e1, self.e2, self.scale, u, v);
        let a = (u + u - F::one()) * self.scale;
        let b = (v + v - F::one()) * self.scale;
        (n, Float::sqrt(a * a + b * b))
    }

    /// The block at `(u, v)`.
    pub fn forward(&self, u: F, v: F) -> T::Out {
        let (n, r) = self.point(u, v);
        self.target.lift(n, r)
    }

    /// `(u, v)` of the sphere point `n` on the cap: the logarithm (the module's note).
    pub fn inverse_point(&self, n: [F; 3]) -> (F, F) {
        let c = dot(n, self.n0);
        let t = [
            n[0] - c * self.n0[0],
            n[1] - c * self.n0[1],
            n[2] - c * self.n0[2],
        ];
        let tn = Float::sqrt(dot(t, t));
        let k = if tn == F::zero() {
            F::zero()
        } else {
            Real::arctan2(tn, c) / tn
        };
        let d = [k * t[0], k * t[1], k * t[2]];
        let two = F::one() + F::one();
        let half = F::one() / two;
        (
            half * (dot(d, self.e1) / self.scale + F::one()),
            half * (dot(d, self.e2) / self.scale + F::one()),
        )
    }

    /// `(u, v)` of a block, `None` for a blank.
    pub fn inverse(&self, out: &T::Out) -> Option<(F, F)> {
        self.target.lower(out).map(|n| self.inverse_point(n))
    }
}

/// The shape sphere: the point is the block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shape;

impl<F: Float> SphereTarget<F> for Shape {
    type Out = [F; 3];
    fn lift(&self, n: [F; 3], _r: F) -> [F; 3] {
        n
    }
    fn lower(&self, out: &[F; 3]) -> Option<[F; 3]> {
        Some(*out)
    }
}

/// The momentum sphere at a fixed configuration `r` (centre-of-mass frame) and masses.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Momentum<F> {
    /// The masses.
    pub m: [F; 3],
    /// The positions, centre of mass at the origin.
    pub pos: [[F; 2]; 3],
    /// The held `L_z`.
    pub l: F,
    /// The held kinetic energy `K*`.
    pub k: F,
}

/// Jacobi data of a configuration: `z` in weighted coordinates, `I = |z|²`.
struct Jacobi<F> {
    z: [F; 4],
    mu: [F; 2],
    inertia: F,
}

impl<F: Float + Real> Momentum<F> {
    fn jacobi(&self) -> Jacobi<F> {
        let [m0, m1, m2] = self.m;
        let (m01, mt) = (m0 + m1, m0 + m1 + m2);
        let mu = [m0 * m1 / m01, m01 * m2 / mt];
        let (r0, r1, r2) = (self.pos[0], self.pos[1], self.pos[2]);
        let rho = [r1[0] - r0[0], r1[1] - r0[1]];
        let lam = [
            r2[0] - (m0 * r0[0] + m1 * r1[0]) / m01,
            r2[1] - (m0 * r0[1] + m1 * r1[1]) / m01,
        ];
        let (sr, sl) = (Float::sqrt(mu[0]), Float::sqrt(mu[1]));
        let z = [sr * rho[0], sr * rho[1], sl * lam[0], sl * lam[1]];
        let inertia = z.iter().fold(F::zero(), |s, &x| s + x * x);
        Jacobi { z, mu, inertia }
    }

    /// The radius `a = √(2K* − L*²/I)` of the sphere, `None` where `2K* < L*²/I` (no velocity holds both).
    pub fn radius(&self) -> Option<F> {
        let two = F::one() + F::one();
        let f = two * self.k - self.l * self.l / self.jacobi().inertia;
        (f >= F::zero()).then(|| Float::sqrt(f))
    }

    /// Weighted Jacobi velocities to body velocities (centre-of-mass velocity 0).
    fn bodies(&self, j: &Jacobi<F>, zd: [F; 4]) -> [[F; 2]; 3] {
        let [m0, m1, m2] = self.m;
        let (m01, mt) = (m0 + m1, m0 + m1 + m2);
        let (sr, sl) = (Float::sqrt(j.mu[0]), Float::sqrt(j.mu[1]));
        let rd = [zd[0] / sr, zd[1] / sr];
        let ld = [zd[2] / sl, zd[3] / sl];
        let mut v = [[F::zero(); 2]; 3];
        for c in 0..2 {
            let cm01 = -(m2 / mt) * ld[c];
            v[0][c] = cm01 - (m1 / m01) * rd[c];
            v[1][c] = cm01 + (m0 / m01) * rd[c];
            v[2][c] = (m01 / mt) * ld[c];
        }
        v
    }

    fn jacobi_velocity(&self, j: &Jacobi<F>, v: &[[F; 2]; 3]) -> [F; 4] {
        let [m0, m1, _] = self.m;
        let m01 = m0 + m1;
        let (sr, sl) = (Float::sqrt(j.mu[0]), Float::sqrt(j.mu[1]));
        let c = |k: usize| {
            (
                sr * (v[1][k] - v[0][k]),
                sl * (v[2][k] - (m0 * v[0][k] + m1 * v[1][k]) / m01),
            )
        };
        let (x, y) = (c(0), c(1));
        [x.0, y.0, x.1, y.1]
    }

    /// The frame `(w, e₁, e₂)` in weighted Jacobi coordinates (the module's note), each of norm 1.
    fn frame(j: &Jacobi<F>) -> [[F; 4]; 3] {
        let s = Float::sqrt(j.inertia);
        let [a, b, c, d] = j.z;
        [
            [a / s, b / s, c / s, d / s],
            [-c / s, d / s, a / s, -b / s],
            [-d / s, -c / s, b / s, a / s],
        ]
    }

    /// `(L*/I)·J r` in weighted Jacobi coordinates.
    fn rigid(&self, j: &Jacobi<F>) -> [F; 4] {
        let q = self.l / j.inertia;
        [-q * j.z[1], q * j.z[0], -q * j.z[3], q * j.z[2]]
    }
}

impl<F: Float + Real> SphereTarget<F> for Momentum<F> {
    type Out = [[F; 2]; 3];

    fn lift(&self, n: [F; 3], _r: F) -> [[F; 2]; 3] {
        let j = self.jacobi();
        let a = self.radius().unwrap_or_else(F::zero);
        let f = Self::frame(&j);
        let rg = self.rigid(&j);
        let mut zd = rg;
        for i in 0..4 {
            zd[i] = zd[i] + a * (n[0] * f[0][i] + n[1] * f[1][i] + n[2] * f[2][i]);
        }
        self.bodies(&j, zd)
    }

    fn lower(&self, out: &[[F; 2]; 3]) -> Option<[F; 3]> {
        let a = self.radius()?;
        if a == F::zero() {
            return None;
        }
        let j = self.jacobi();
        let zd = self.jacobi_velocity(&j, out);
        let rg = self.rigid(&j);
        let f = Self::frame(&j);
        let mut n = [F::zero(); 3];
        for (k, nk) in n.iter_mut().enumerate() {
            for i in 0..4 {
                *nk = *nk + (zd[i] - rg[i]) * f[k][i] / a;
            }
        }
        Some(n)
    }
}

/// The mass sphere: `n = (√m₀, √m₁, √m₂)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mass<F> {
    /// The buffer: a mass set needs every `mᵢ ≥ ε_m`.
    pub eps_m: F,
}

/// A pixel of the mass sphere.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MassPoint<F> {
    /// The masses, `Σ mᵢ = 1`.
    Masses([F; 3]),
    /// Outside the simplex, or past `r = π`: not a mass set, out of the count.
    Blank,
}

impl<F: Float + Real> SphereTarget<F> for Mass<F> {
    type Out = MassPoint<F>;

    fn lift(&self, n: [F; 3], r: F) -> MassPoint<F> {
        let m = [n[0] * n[0], n[1] * n[1], n[2] * n[2]];
        let pi = F::from(core::f64::consts::PI).unwrap_or_else(F::zero);
        let inside =
            r < pi && n.iter().all(|&x| x > F::zero()) && m.iter().all(|&x| x >= self.eps_m);
        if inside {
            MassPoint::Masses(m)
        } else {
            MassPoint::Blank
        }
    }

    fn lower(&self, out: &MassPoint<F>) -> Option<[F; 3]> {
        match out {
            MassPoint::Masses(m) => Some([Float::sqrt(m[0]), Float::sqrt(m[1]), Float::sqrt(m[2])]),
            MassPoint::Blank => None,
        }
    }
}

impl<F: Float> ExpMap<F, Mass<F>> {
    /// The mass sphere about equal masses, `n₀ = (1,1,1)/√3`, a frame of the plane `Σ nᵢ = 0`.
    pub fn equal_masses(scale: F, eps_m: F) -> Self {
        let f = |x: f64| F::from(x).unwrap_or_else(F::zero);
        let (s2, s3, s6) = (
            f(2f64.sqrt().recip()),
            f(3f64.sqrt().recip()),
            f(6f64.sqrt().recip()),
        );
        ExpMap {
            n0: [s3, s3, s3],
            e1: [s2, -s2, F::zero()],
            e2: [s6, s6, -(s6 + s6)],
            scale,
            target: Mass { eps_m },
        }
    }
}
