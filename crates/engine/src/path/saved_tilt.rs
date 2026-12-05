//! The tilt of a chart saved at a tilt: its stored pair `(q₁, q₂)` is not orthonormal and its named dimensions are
//! not off its plane, so both tilt maps act in the orthonormal frame `(q̂₁, q̂₂⊥, t̂_X, t̂_Y)` built from it, and the
//! tilted pair is the stored pair carried by the map: `(M q₁, M q₂)`.
//!
//! - `q̂₁ = q₁/|q₁|`, `q̂₂⊥ = normalise(q₂ − (q₂·q̂₁) q̂₁)`.
//! - A target `e` is projected off the plane and normalised, `t̂ = t/|t|`; the second is also orthogonalised against
//!   the first. A dimension whose `|t|²` is at most the `vanishes` the caller names is no target; a second that
//!   vanishes is the one-target case.
//! - `M` is [`latent_basis`] on `(a, b, X, Y) → (q̂₁, q̂₂⊥, t̂_X, t̂_Y)`. At both angles 0 the stored pair is returned as
//!   it is, so the chart reopens bit for bit.
//!
//! Don't re-orthonormalise the stored pair: a pair saved under Lean each axis with one target and both angles set is
//! skewed, and carrying `q₂` rather than giving `M q̂₂⊥` the length `|q₂|` keeps the tilt continuous at 0.

use super::tilt::{latent_basis, LatentFrame, TiltSpec};
use crate::contract::sim_config::{Latent, Plane, LATENT_DIM};

/// `a + k b`.
fn add(a: &Latent, k: f64, b: &Latent) -> Latent {
    std::array::from_fn(|i| a[i] + k * b[i])
}

/// `a · b`.
fn dot(a: &Latent, b: &Latent) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// The length of `v`.
fn norm(v: &Latent) -> f64 {
    v.iter().map(|x| x * x).sum::<f64>().sqrt()
}

/// The orthonormal frame of a stored pair, and the pair in it.
#[derive(Clone, Copy, Debug)]
pub struct Oblique {
    /// `q̂₁`.
    e1: Latent,
    /// `q̂₂⊥`.
    e2: Latent,
    /// `|q₁|`.
    l1: f64,
    /// `q₂·q̂₁`.
    c1: f64,
    /// `q₂·q̂₂⊥`, `|q₂⊥|`.
    c2: f64,
}

impl Oblique {
    /// The frame of `plane`'s pair; `None` where it spans no plane or is not finite.
    pub fn of(plane: &Plane) -> Option<Self> {
        let l1 = norm(&plane.q1);
        let e1 = plane.q1.map(|v| v / l1);
        let c1 = dot(&plane.q2, &e1);
        let off = add(&plane.q2, -c1, &e1);
        let c2 = norm(&off);
        let e2 = off.map(|v| v / c2);
        let finite = [l1, c1, c2].iter().all(|v| v.is_finite());
        (finite && l1 > 0.0 && c2 > 0.0).then_some(Self { e1, e2, l1, c1, c2 })
    }

    /// The dimension `d` projected off the plane, and off `against` where given, normalised, and whether the
    /// projection moved it; `None` where its squared length is at most `vanishes`.
    pub fn target(
        &self,
        d: usize,
        against: Option<&Latent>,
        vanishes: f64,
    ) -> Option<(Latent, bool)> {
        let moved = self.e1[d] != 0.0 || self.e2[d] != 0.0;
        let axis: Latent = std::array::from_fn(|j| if j == d { 1.0 } else { 0.0 });
        let mut t = add(&add(&axis, -self.e1[d], &self.e1), -self.e2[d], &self.e2);
        if let Some(h) = against {
            t = add(&t, -dot(&t, h), h);
        }
        let square = dot(&t, &t);
        (square > vanishes).then(|| (t.map(|v| v / square.sqrt()), moved))
    }

    /// The dimensions a pair on the named axes `(a, b)` offers as targets: every dimension but those two, projected off
    /// the plane, the vanishing ones dropped, each with whether the projection moved it.
    pub fn offers(&self, (a, b): (usize, usize), vanishes: f64) -> Vec<(usize, bool)> {
        (0..LATENT_DIM)
            .filter(|&d| d != a && d != b)
            .filter_map(|d| self.target(d, None, vanishes).map(|(_, moved)| (d, moved)))
            .collect()
    }

    /// The pair `plane` has under the tilt `spec`, on the named axes `(a, b)`, at the stored scale; `None` where a
    /// target of `spec` is not a dimension off those axes, is not offered, or the tilt gives no finite pair.
    pub fn tilted(
        &self,
        plane: &Plane,
        (a, b): (usize, usize),
        spec: &TiltSpec,
        vanishes: f64,
    ) -> Option<(Latent, Latent)> {
        if spec.tau1 == 0.0 && spec.tau2 == 0.0 {
            return Some((plane.q1, plane.q2));
        }
        let (x, y) = (usize::try_from(spec.x).ok()?, usize::try_from(spec.y).ok()?);
        let ok = |d: usize| d < LATENT_DIM && d != a && d != b;
        if !(ok(x) && ok(y)) {
            return None;
        }
        let (tx, _) = self.target(x, None, vanishes)?;
        let ty = if y == x {
            None
        } else {
            self.target(y, Some(&tx), vanishes).map(|(t, _)| t)
        };
        let on = TiltSpec {
            x: 2,
            y: if ty.is_some() { 3 } else { 2 },
            ..*spec
        };
        let frame = LatentFrame {
            a: 0,
            b: 1,
            scale: 1.0,
            gamma: 0.0,
        };
        let (u1, u2) = latent_basis(&frame, &on)?;
        let zero = [0.0; LATENT_DIM];
        let image = |u: &Latent| {
            let mut w = add(&add(&zero, u[0], &self.e1), u[1], &self.e2);
            w = add(&w, u[2], &tx);
            match &ty {
                Some(ty) => add(&w, u[3], ty),
                None => w,
            }
        };
        let (w1, w2) = (image(&u1), image(&u2));
        let q1 = w1.map(|v| v * self.l1);
        let q2 = add(&w2.map(|v| v * self.c2), self.c1, &w1);
        let finite = q1.iter().chain(&q2).all(|v| v.is_finite());
        finite.then_some((q1, q2))
    }
}
