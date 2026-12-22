//! Plane to plane (design § 17.7; export contract Part 3, "basis pairs by Grassmannian interpolation"): the frame
//! `(q₁, q₂)` of a latent window carried from one end's to the other's along the geodesic of the planes they span, its
//! in-plane rotation and its scale eased on the same `s`, `z₀` eased componentwise. A linear blend of two frames
//! squashes (planes swapped give area 0 at `s = ½`); this keeps the frame orthonormal and reaches `B`'s plane.
//!
//! **The geodesic.** Each frame is `F = E·K`, `E` its orthonormal basis (Gram–Schmidt from `q₁`) and `K` upper
//! triangular with a positive diagonal, the scales. The principal angles between the planes come from the singular value
//! decomposition of `M = E_Aᵀ E_B`, which pairs a principal vector `a_i` of `A` with one `b_i` of `B`; each pair turns by
//! `θ_i = atan2(‖w_i‖, a_i·b_i)`, `w_i = b_i − a_i(a_i·b_i)`, in the direction `w_i/‖w_i‖`. Don't read the angle off
//! `arccos(a_i·b_i)`: the cosine of a small angle rounds to 1, so planes `δ` apart reach each other only to about `δ`
//! (1.9·10⁻⁹ at `δ = 10⁻⁶`), while `w_i` is formed from the difference and keeps its digits down to `δ = 10⁻¹³`.
//!
//! **What the geodesic leaves open, as the design closes it.**
//! - *In-plane rotation.* The transported frame reaches `B`'s plane but not `B`'s `(q₁, q₂)`. The polar rotation of
//!   each end's frame, relative to the transported basis, is eased on `s` by the shortest way, and the scale is
//!   log-lerped, the rest of the frame lerped and renormalised.
//! - *Handedness.* Where `E_B` is `E_A`'s mirror image in the plane, no rotation within the plane reaches it. The
//!   second principal pair then runs to `−b₂`, the far side, `π − θ₂`. At `θ₂ = 0` its axis is free, a tie settled
//!   by the plane alone: the coordinate axis with the largest part off the plane (the lowest index on a tie), taken off
//!   it. The tie also holds where `‖w₂‖ ≤ √ε`, the great circle's own threshold (§ 17.2).
//! - *Orthogonal planes.* All angles 90° have no unique geodesic; the pairing is `q₁ → q₁′`, `q₂ → q₂′` (the
//!   singular decomposition of an exactly zero `M` is the identity pairing). The choice is the segment's, not a pixel's.

use crate::contract::sim_config::{Latent, Plane};
use crate::nav::{axpy, norm, scaled, NavError};

use super::{Family, PathError, View};

type Vector = Latent;

/// How a principal angle is read off a pair of unit vectors: [`AngleRule::Atan2`], the design's, or under the controls
/// the cosine's `arccos`, which loses half its digits near a cosine of 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AngleRule {
    /// `atan2(‖w‖, a·b)` on the difference vector.
    Atan2,
    /// `arccos(a·b)`.
    #[cfg(feature = "controls")]
    Arccos,
}

fn dot(a: &Vector, b: &Vector) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

fn sub(a: &Vector, b: &Vector) -> Vector {
    std::array::from_fn(|i| a[i] - b[i])
}

/// `‖w‖`, by the navigation module's norm.
fn scaled_norm(w: &Vector) -> f64 {
    norm(w)
}

/// A frame split into its orthonormal basis and its scales.
struct Frame {
    e: [Vector; 2],
    /// Upper triangular `K`, `F = E·K`: `[[r11, r12], [0, r22]]`.
    k: [[f64; 2]; 2],
}

fn frame(q1: &Vector, q2: &Vector) -> Result<Frame, NavError> {
    let r11 = norm(q1);
    if !(r11 > 0.0 && r11.is_finite()) {
        return Err(NavError::DegeneratePlane);
    }
    let e1 = scaled(q1, 1.0 / r11);
    let r12 = dot(&e1, q2);
    let w = axpy(q2, -r12, &e1);
    let r22 = norm(&w);
    if !(r22 > 0.0 && r22.is_finite()) {
        return Err(NavError::DegeneratePlane);
    }
    let e2 = scaled(&w, 1.0 / r22);
    Ok(Frame {
        e: [e1, e2],
        k: [[r11, r12], [0.0, r22]],
    })
}

type Matrix = [[f64; 2]; 2];

fn rot(angle: f64) -> Matrix {
    let (s, c) = (libm::sin(angle), libm::cos(angle));
    [[c, -s], [s, c]]
}

fn mul(a: &Matrix, b: &Matrix) -> Matrix {
    std::array::from_fn(|i| std::array::from_fn(|j| a[i][0] * b[0][j] + a[i][1] * b[1][j]))
}

fn transpose(a: &Matrix) -> Matrix {
    [[a[0][0], a[1][0]], [a[0][1], a[1][1]]]
}

fn det(a: &Matrix) -> f64 {
    a[0][0] * a[1][1] - a[0][1] * a[1][0]
}

/// `M = U·diag(σ)·Vᵀ` for a 2×2 `M`, `σ₁ ≥ σ₂ ≥ 0`, `U` and `V` orthogonal (a reflection where `det M < 0`).
fn svd(m: &Matrix) -> (Matrix, [f64; 2], Matrix) {
    let (e, f) = ((m[0][0] + m[1][1]) / 2.0, (m[0][0] - m[1][1]) / 2.0);
    let (g, h) = ((m[1][0] + m[0][1]) / 2.0, (m[1][0] - m[0][1]) / 2.0);
    let (q, r) = (libm::hypot(e, h), libm::hypot(f, g));
    let (a1, a2) = (libm::atan2(g, f), libm::atan2(h, e));
    let (beta, gamma) = ((a2 - a1) / 2.0, (a2 + a1) / 2.0);
    let mut u = rot(gamma);
    let v = transpose(&rot(beta));
    let (s1, s2) = (q + r, q - r);
    if s2 < 0.0 {
        u[0][1] = -u[0][1];
        u[1][1] = -u[1][1];
    }
    (u, [s1, s2.abs()], v)
}

/// The plane's tie direction at `a`: the coordinate axis with the largest part off the span of `e`, taken off it and
/// normalised, the lowest index on a tie.
fn tie_direction(e: &[Vector; 2]) -> Vector {
    let off = |axis: usize| -> Vector {
        let mut v = [0.0; 8];
        v[axis] = 1.0;
        let v = axpy(&v, -e[0][axis], &e[0]);
        axpy(&v, -dot(&v, &e[1]), &e[1])
    };
    let mut best = 0;
    for axis in 1..8 {
        if norm(&off(axis)) > norm(&off(best)) {
            best = axis;
        }
    }
    let v = off(best);
    scaled(&v, 1.0 / norm(&v))
}

/// A principal pair's rotation: its angle, and the direction it turns toward.
struct Turn {
    theta: f64,
    toward: Vector,
}

fn turn(a: &Vector, b: &Vector, e: &[Vector; 2], rule: AngleRule) -> Turn {
    let c = dot(a, b);
    let w = sub(b, &axpy(&[0.0; 8], c, a));
    let nw = scaled_norm(&w);
    let tied = c < 0.0 && nw <= f64::EPSILON.sqrt();
    if tied {
        return Turn {
            theta: core::f64::consts::PI,
            toward: tie_direction(e),
        };
    }
    if nw == 0.0 {
        return Turn {
            theta: 0.0,
            toward: [0.0; 8],
        };
    }
    let theta = match rule {
        AngleRule::Atan2 => libm::atan2(nw, c),
        #[cfg(feature = "controls")]
        AngleRule::Arccos => libm::acos(c.clamp(-1.0, 1.0)),
    };
    Turn {
        theta,
        toward: scaled(&w, 1.0 / nw),
    }
}

/// The polar decomposition of a 2×2 `C` with a positive determinant: its rotation angle and its symmetric factor.
fn polar(c: &Matrix) -> (f64, Matrix) {
    let phi = libm::atan2(c[1][0] - c[0][1], c[0][0] + c[1][1]);
    (phi, mul(&transpose(&rot(phi)), c))
}

/// `exp(ln a + s(ln b − ln a))`.
pub(crate) fn log_lerp(a: f64, b: f64, s: f64) -> f64 {
    libm::exp(libm::log(a) + s * (libm::log(b) - libm::log(a)))
}

/// The frame of the geodesic between `a`'s and `b`'s planes at `s`, `z₀` eased componentwise
/// ([the module's note](self)). The ends are the end rule's, never this formula's; `s = 1` is the formula's value, for
/// the reach it is tested on. [`PathError::Nav`] for a frame whose two vectors are parallel or zero.
pub fn geodesic(a: &Plane, b: &Plane, s: f64) -> Result<Plane, PathError> {
    geodesic_with(a, b, s, AngleRule::Atan2)
}

/// [`geodesic`] with the principal angle read by `rule`.
pub fn geodesic_with(a: &Plane, b: &Plane, s: f64, rule: AngleRule) -> Result<Plane, PathError> {
    let (fa, fb) = (frame(&a.q1, &a.q2)?, frame(&b.q1, &b.q2)?);
    let m: Matrix = std::array::from_fn(|i| std::array::from_fn(|j| dot(&fa.e[i], &fb.e[j])));
    let (mut u, sigma, mut v) = svd(&m);
    if sigma[0] <= 4.0 * f64::EPSILON {
        (u, v) = ([[1.0, 0.0], [0.0, 1.0]], [[1.0, 0.0], [0.0, 1.0]]);
    }
    let pair = |basis: &[Vector; 2], x: &Matrix, i: usize| -> Vector {
        std::array::from_fn(|r| basis[0][r] * x[0][i] + basis[1][r] * x[1][i])
    };
    let pa: [Vector; 2] = [pair(&fa.e, &u, 0), pair(&fa.e, &u, 1)];
    let mut pb: [Vector; 2] = [pair(&fb.e, &v, 0), pair(&fb.e, &v, 1)];
    if det(&u) * det(&v) < 0.0 {
        pb[1] = pb[1].map(|x| -x);
    }
    let turns = [
        turn(&pa[0], &pb[0], &fa.e, rule),
        turn(&pa[1], &pb[1], &fa.e, rule),
    ];
    let moved = |s: f64| -> [Vector; 2] {
        let principal: [Vector; 2] = std::array::from_fn(|i| {
            let (sin, cos) = (libm::sin(s * turns[i].theta), libm::cos(s * turns[i].theta));
            std::array::from_fn(|r| cos * pa[i][r] + sin * turns[i].toward[r])
        });
        // The principal basis back in `A`'s: `E(s) = [a₁(s) a₂(s)]·Uᵀ`.
        std::array::from_fn(|j| {
            std::array::from_fn(|r| principal[0][r] * u[j][0] + principal[1][r] * u[j][1])
        })
    };
    let at_s = moved(s);
    let at_one = moved(1.0);
    // `E_B = E(1)·X`, `X` orthogonal with a positive determinant after the far-side choice.
    let x: Matrix = std::array::from_fn(|i| std::array::from_fn(|j| dot(&at_one[i], &fb.e[j])));
    let ca = fa.k;
    let cb = mul(&x, &fb.k);
    let ((phi_a, pa_sym), (phi_b, pb_sym)) = (polar(&ca), polar(&cb));
    let tau = 2.0 * core::f64::consts::PI;
    let turn_between = {
        let d = phi_b - phi_a;
        d - tau * libm::round(d / tau)
    };
    let (sig_a, sig_b) = (det(&pa_sym).sqrt(), det(&pb_sym).sqrt());
    let unit = |p: &Matrix, sig: f64| -> Matrix {
        std::array::from_fn(|i| std::array::from_fn(|j| p[i][j] / sig))
    };
    let (ua, ub) = (unit(&pa_sym, sig_a), unit(&pb_sym, sig_b));
    let mixed: Matrix =
        std::array::from_fn(|i| std::array::from_fn(|j| (1.0 - s) * ua[i][j] + s * ub[i][j]));
    let norm_mixed = det(&mixed).sqrt();
    let scale = log_lerp(sig_a, sig_b, s) / norm_mixed;
    let p_s: Matrix = std::array::from_fn(|i| std::array::from_fn(|j| scale * mixed[i][j]));
    let c_s = mul(&rot(phi_a + s * turn_between), &p_s);
    let column = |j: usize| -> Vector {
        std::array::from_fn(|r| at_s[0][r] * c_s[0][j] + at_s[1][r] * c_s[1][j])
    };
    let z0 = std::array::from_fn(|i| a.z0[i] + s * (b.z0[i] - a.z0[i]));
    Ok(Plane {
        z0,
        q1: column(0),
        q2: column(1),
    })
}

/// Whether the ends `a` and `b` can be eased: one map, no lock, differing in the window alone (the plane, or a kernel
/// map's window), and for `plane_only` a latent plane. A field the arm does not ease would jump at `s = 1`, so a
/// difference in one is refused here and not shown as a seam.
pub(super) fn check_ends(a: &View, b: &View, plane_only: bool) -> Result<(), PathError> {
    if a.map != b.map {
        return Err(PathError::WrongMap);
    }
    if plane_only && !latent_like(a) {
        return Err(PathError::WrongMap);
    }
    if a.pin.is_some() || b.pin.is_some() || a.anchor.is_some() || b.anchor.is_some() {
        return Err(PathError::Refused("a window eased under a lock"));
    }
    if a.tilt != b.tilt || a.pivot != b.pivot {
        return Err(PathError::Refused("ends with different tilts of their own"));
    }
    let mut sb = b.sim.keyed();
    sb.plane = a.sim.plane.clone();
    sb.chart.window = a.sim.chart.window;
    if a.sim.keyed() != sb || a.sim.slice != b.sim.slice || a.sim.lock != b.sim.lock {
        return Err(PathError::Refused(
            "ends differing in more than the window: a chart change is the blend's",
        ));
    }
    Ok(())
}

/// Whether the view's window is a latent plane.
fn latent_like(view: &View) -> bool {
    matches!(view.window(), super::ViewWindow::Plane(_))
}

/// The frame of `family`, [`Family::PlaneRotation`] or [`Family::WindowEase`], from `a` to `b` at `0 < s < 1`.
pub(super) fn eased(a: &View, b: &View, s: f64, family: &Family) -> Result<View, PathError> {
    let mut view = a.clone();
    match (latent_like(a), family) {
        (true, _) => {
            let plane = geodesic(a.plane()?, b.plane()?, s)?;
            view.sim.plane = plane;
        }
        (false, Family::WindowEase) => {
            let (wa, wb) = (&a.sim.chart.window, &b.sim.chart.window);
            view.sim.chart.window.centre =
                std::array::from_fn(|i| wa.centre[i] + s * (wb.centre[i] - wa.centre[i]));
            view.sim.chart.window.half =
                std::array::from_fn(|i| log_lerp(wa.half[i], wb.half[i], s));
        }
        (false, _) => return Err(PathError::WrongMap),
    }
    Ok(view)
}
