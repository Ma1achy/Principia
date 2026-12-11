//! The Inspector's canonical representative, the shape-sphere point it sits at, and the two gauge stories pane 2 tells:
//! the stages that take a dragged configuration to its representative, and the round-trip ghost that takes the
//! decoded representative back.
//!
//! **The representative** ([`canonical`]) is `kernel::canon::canonicalise` of the dragged state in its centre-of-mass
//! frame: the centre of mass at the origin, `P = 0`, `ρ̃` on `+x` (`ρ̃_y = 0`, `ρ̃_x > 0`) and `I = |ρ̃|² + |λ̃|² = 1`.
//! The sign of `λ̃_y` is kept: the state is not mirrored, so a clockwise configuration stays clockwise and its shape
//! point is in the lower hemisphere. Don't fold it with the JS tool's `canonicalise` (which mirrors so that `β ∈
//! (0, π)`): the mirror twin is a different configuration with its own point, and the unwrap shows both halves.
//!
//! **The point** ([`hopf`]) is `n = (|ρ̃|² − |λ̃|², 2ρ̃·λ̃, 2ρ̃×λ̃)/I` of the mass-weighted Jacobi vectors, on any
//! configuration: it is the same in every frame, scale and rotation, so the dragged state and its representative have
//! one point. `θ = atan2(n₂, n₁)` on `[0, 2π)` and `φ = acos(n₃)` on `[0, π]`; `L⁺` of equal masses is `φ = 0`, the
//! collinear configurations are the equator `φ = π/2`, and the binary collisions are on the equator at angles that
//! depend on the masses ([`landmarks`]).
//!
//! **The stages** ([`Gauge`]) are the four whole-system handles run forwards, translate → boost → rotate → scale, one
//! reduction step each; [`Gauge::at`] is the configuration a fraction of the way along, so a window can animate them
//! and freeze one.
//!
//! **The ghost** ([`round_trip_ghost`]) decodes the state's own latent point, pushes the result back through the
//! inverse of the stages and compares it with the dragged state. Any difference is round-trip error, never a gauge
//! move. The decode is a parameter so a test can hand it a broken one: the Inspector links no decode of its own
//! ([`PlainIc::of_latent`] is the engine's).

use kernel::canon::canonicalise;
use kernel::shape::{landmarks as kernel_landmarks, shape_vec, weighted_jacobi};

use crate::contract::sim_config::Latent;
use crate::inspector::ic_edit::PlainIc;

/// A point of the shape sphere, `n` and its angles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hopf {
    /// The unit vector `n = (u, v, w)`.
    pub n: [f64; 3],
    /// The azimuth `atan2(v, u)` on `[0, 2π)`.
    pub theta: f64,
    /// The polar angle `acos(w)` on `[0, π]`, `L⁺` of equal masses at 0.
    pub phi: f64,
}

impl Hopf {
    /// The angles of the unit vector `n`.
    pub fn of_n(n: [f64; 3]) -> Self {
        let mut theta = libm::atan2(n[1], n[0]);
        if theta < 0.0 {
            theta += std::f64::consts::TAU;
        }
        Self {
            n,
            theta,
            phi: libm::acos(n[2].clamp(-1.0, 1.0)),
        }
    }
}

/// The masses as ratios summing to 1, or `None` where one is not positive and finite.
fn normalised(m: [f64; 3]) -> Option<[f64; 3]> {
    if !m.iter().all(|m| m.is_finite() && *m > 0.0) {
        return None;
    }
    let big: f64 = m.iter().sum();
    Some(m.map(|m| m / big))
}

/// The shape-sphere point of the configuration `r` under masses `m` (ratios), in the lab frame, at any scale, signed:
/// `None` where a mass is off, a coordinate is not finite or the bodies are all at one point.
pub fn hopf(m: [f64; 3], r: [[f64; 2]; 3]) -> Option<Hopf> {
    let m = normalised(m)?;
    if !r.iter().flatten().all(|x| x.is_finite()) {
        return None;
    }
    let (rho, lambda) = weighted_jacobi(r, m);
    let inertia = rho[0] * rho[0] + rho[1] * rho[1] + lambda[0] * lambda[0] + lambda[1] * lambda[1];
    (inertia > 0.0 && inertia.is_finite()).then(|| Hopf::of_n(shape_vec(rho, lambda)))
}

/// The shape-sphere landmarks under the masses `m`, each from the masses and never fixed: the three binary collisions
/// on the equator and the two equilateral triangles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Landmarks {
    /// The binary collisions, `bc[k]` the one where the pair opposite body `k` coincides.
    pub bc: [Hopf; 3],
    /// `L⁺`: the equilateral triangle 0 → 1 → 2 anticlockwise, at the pole `φ = 0` for equal masses only.
    pub l_plus: Hopf,
    /// `L⁻`, its mirror.
    pub l_minus: Hopf,
}

/// The landmarks under `m` (ratios), `None` where a mass is off.
pub fn landmarks(m: [f64; 3]) -> Option<Landmarks> {
    let l = kernel_landmarks(normalised(m)?);
    Some(Landmarks {
        bc: l.bc.map(Hopf::of_n),
        l_plus: Hopf::of_n(l.l_plus),
        l_minus: Hopf::of_n(l.l_minus),
    })
}

/// The canonical representative of a dragged state, and what was read off it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Canonical {
    /// The representative as plain bodies: `Σm = 1`, the centre of mass at the origin, `P = 0`, `ρ̃` on `+x`, `I = 1`.
    pub ic: PlainIc,
    /// `ρ̃`: on `+x`, `(√μ_ρ·|ρ|, 0)`.
    pub rho_t: [f64; 2],
    /// `λ̃`, its `y` the sign of the orientation.
    pub lambda_t: [f64; 2],
    /// The chart's momentum for `ρ`: `p₁ + p₂·m₁/(m₀ + m₁)`.
    pub p_rho: [f64; 2],
    /// The chart's momentum for `λ`: `p₂`.
    pub p_lambda: [f64; 2],
    /// The shape-sphere point.
    pub hopf: Hopf,
    /// `ℓ = √I_in`: the scale `canonicalise` took out.
    pub ell: f64,
    /// The turn `canonicalise` took out: `ρ` was at angle `φ`, the representative's at 0.
    pub rotation: f64,
    /// The latent point `encode` returns for it, `None` where it has none.
    pub z: Option<Latent>,
}

/// The canonical representative of `ic` (the module's note); `None` where `ic` has no centre-of-mass frame or its
/// inner pair or its size is nothing.
pub fn canonical(ic: &PlainIc) -> Option<Canonical> {
    let frame = ic.com_frame()?;
    let out = canonicalise(&frame);
    let m = out.ic.m;
    let (rho_t, lambda_t) = weighted_jacobi(out.ic.r, m);
    let hopf = hopf(m, out.ic.r)?;
    let m01 = m[0] + m[1];
    let p = out.ic.p;
    let p_rho = [0, 1].map(|c| p[1][c] + p[2][c] * m[1] / m01);
    let ell = libm::sqrt(out.i_in);
    (ell > 0.0 && ell.is_finite()).then_some(Canonical {
        ic: PlainIc {
            m,
            r: out.ic.r,
            v: std::array::from_fn(|k| p[k].map(|x| x / m[k])),
        },
        rho_t,
        lambda_t,
        p_rho,
        p_lambda: p[2],
        hopf,
        ell,
        rotation: out.phi,
        z: ic.latent(),
    })
}

/// The gauge transform `g` from a dragged state to its representative, as its four named steps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gauge {
    /// The dragged state with its masses as ratios.
    pub start: PlainIc,
    /// Step 1, translate: the centre of mass.
    pub centre: [f64; 2],
    /// Step 2, boost: the velocity of the centre of mass.
    pub boost: [f64; 2],
    /// Step 3, rotate: the angle of `ρ`, undone.
    pub angle: f64,
    /// Step 4, scale: `ℓ = √I`, divided out.
    pub ell: f64,
}

/// The four stage names, in order.
pub const STAGES: [&str; 4] = ["translate", "boost", "rotate", "scale"];

impl Gauge {
    /// The gauge of `ic`; `None` where it has no representative (the module's note).
    pub fn of(ic: &PlainIc) -> Option<Self> {
        let m = normalised(ic.m)?;
        let start = PlainIc { m, ..*ic };
        let c = canonical(ic)?;
        Some(Self {
            start,
            centre: start.centre(),
            boost: start.v_com(),
            angle: c.rotation,
            ell: c.ell,
        })
    }

    /// The state after `stage` whole steps (0 the dragged one, 4 the representative) and `fraction` of the next:
    /// translation and boost along a line, the turn by a share of the angle, the scale by a share of the exponent.
    pub fn at(&self, stage: usize, fraction: f64) -> PlainIc {
        let mut ic = self.start;
        let reach = |k: usize| (stage as f64 + fraction - k as f64).clamp(0.0, 1.0);
        let t = reach(0);
        ic.translate([-t * self.centre[0], -t * self.centre[1]]);
        let t = reach(1);
        ic.boost([-t * self.boost[0], -t * self.boost[1]]);
        ic.rotate(-reach(2) * self.angle, [0.0, 0.0]);
        ic.scale(libm::pow(self.ell, -reach(3)), [0.0, 0.0]);
        ic
    }

    /// The `s`-th of the five stage states, 0 to 4.
    pub fn stage(&self, s: usize) -> PlainIc {
        self.at(s.min(4), 0.0)
    }

    /// `g⁻¹` on positions: a position of the representative's frame, in the dragged state's: scaled by `ℓ`, turned by
    /// the angle, moved to the centre of mass.
    pub fn restore(&self, p: [f64; 2]) -> [f64; 2] {
        let (s, c) = libm::sincos(self.angle);
        let q = [self.ell * p[0], self.ell * p[1]];
        [
            self.centre[0] + c * q[0] - s * q[1],
            self.centre[1] + s * q[0] + c * q[1],
        ]
    }
}

/// The decode pushed back through `g⁻¹`: where the three bodies are, in the dragged state's frame, and how far from
/// the dragged ones.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ghost {
    /// The bodies of `decode(z)` in the dragged frame.
    pub r: [[f64; 2]; 3],
    /// The largest body offset over the dragged state's size `ℓ`.
    pub error: f64,
}

/// The round-trip ghost of `ic` under `decode` (the module's note): `z` is `ic`'s latent point, `decode(z)` is the
/// representative as the chart gives it, and it is brought back through `g⁻¹`. The engine's decode keeps the
/// orientation (a clockwise state decodes clockwise); a decode that folds onto one hemisphere is mirrored first where
/// the decoded and the dragged orientations differ, read off the two shapes and not assumed. `None` where `ic` has no latent point.
pub fn round_trip_ghost(ic: &PlainIc, decode: impl Fn(&Latent) -> PlainIc) -> Option<Ghost> {
    let gauge = Gauge::of(ic)?;
    let z = ic.latent()?;
    let decoded = decode(&z);
    let side = |h: Option<Hopf>| h.map(|h| h.n[2] < 0.0);
    let mirror = side(hopf(decoded.m, decoded.r)) != side(hopf(gauge.start.m, gauge.start.r));
    let r = decoded
        .r
        .map(|p| gauge.restore([p[0], if mirror { -p[1] } else { p[1] }]));
    let miss = (0..3)
        .map(|k| libm::hypot(r[k][0] - ic.r[k][0], r[k][1] - ic.r[k][1]))
        .fold(0.0, f64::max);
    Some(Ghost {
        r,
        error: miss / gauge.ell,
    })
}

/// [`round_trip_ghost`] under the engine's decode: the chart at its defaults, f64.
pub fn ghost(ic: &PlainIc) -> Option<Ghost> {
    round_trip_ghost(ic, PlainIc::of_latent)
}
