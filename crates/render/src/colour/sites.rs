//! The static site sets of Family A (colour_composition §2): unit directions on S² that are functions of their
//! parameters only, computed here once on the CPU and written into the site-blend node's `sites` list, so the shader
//! never builds one per pixel. The formulas are colour_composition §7.1's.
//!
//! The sites that move with the masses are not here: the shader finds them per pixel
//! ([`scalar_field::physics`](super::scalar_field::physics)).

use std::f64::consts::PI;

/// A direction on the unit sphere.
pub type Site = [f64; 3];

/// The most sites a node's `sites` list holds.
pub const MAX_SITES: usize = crate::assemble::params::LIST_MAX as usize;

/// The six poles `+x, −x, +y, −y, +z, −z`, in dd_colouring §3.2's order.
pub fn axes6() -> Vec<Site> {
    vec![
        [1.0, 0.0, 0.0],
        [-1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, -1.0, 0.0],
        [0.0, 0.0, 1.0],
        [0.0, 0.0, -1.0],
    ]
}

/// The eight sign-octant corners `(±1, ±1, ±1)/√3`, the octant index `4[x ≥ 0] + 2[y ≥ 0] + [z ≥ 0]` counting the
/// all-positive corner last.
pub fn corner8() -> Vec<Site> {
    let c = 1.0 / libm::sqrt(3.0);
    (0..8u8)
        .map(|k| {
            let s = |bit: u8| if k & bit == 0 { -c } else { c };
            [s(4), s(2), s(1)]
        })
        .collect()
}

/// The icosahedron's twelve vertices `(0, ±1, ±φ)`, `(±1, ±φ, 0)`, `(±φ, 0, ±1)` over `‖(0, 1, φ)‖`, `φ = (1+√5)/2`.
pub fn ico12() -> Vec<Site> {
    let phi = (1.0 + libm::sqrt(5.0)) / 2.0;
    let norm = libm::sqrt(1.0 + phi * phi);
    let mut out = Vec::with_capacity(12);
    for a in [1.0, -1.0] {
        for b in [1.0, -1.0] {
            out.push([0.0, a, b * phi]);
            out.push([a, b * phi, 0.0]);
            out.push([a * phi, 0.0, b]);
        }
    }
    out.iter().map(|v| v.map(|x| x / norm)).collect()
}

/// The golden-angle Fibonacci lattice of `n` points: `n_z,i = 1 − 2i/(n − 1)`, `r_i = √(1 − n_z,i²)`,
/// `φ_i = π(√5 − 1)·i`, the point `(r_i cos φ_i, r_i sin φ_i, n_z,i)`. One point is the north pole.
pub fn fib(n: usize) -> Vec<Site> {
    let golden = PI * (libm::sqrt(5.0) - 1.0);
    (0..n)
        .map(|i| {
            let nz = if n > 1 {
                1.0 - 2.0 * i as f64 / (n - 1) as f64
            } else {
                1.0
            };
            let r = libm::sqrt((1.0 - nz * nz).max(0.0));
            let phi = golden * i as f64;
            [r * libm::cos(phi), r * libm::sin(phi), nz]
        })
        .collect()
}

/// `n` points on a great circle: `p_i = (cos(φ₀ + 2πi/n) cos ψ, sin(φ₀ + 2πi/n) cos ψ, sin ψ)`, `ψ = tilt·π/2`, the
/// circle turned by `rot` (`φ₀`, radians). Tilt 0 is the equator; tilt 1 collapses every point onto the north pole.
pub fn ring(n: usize, tilt: f64, rot: f64) -> Vec<Site> {
    let psi = tilt * PI / 2.0;
    let (cp, sp) = (libm::cos(psi), libm::sin(psi));
    (0..n)
        .map(|i| {
            let phi = rot + 2.0 * PI * i as f64 / n as f64;
            [libm::cos(phi) * cp, libm::sin(phi) * cp, sp]
        })
        .collect()
}

/// A site set flattened as the node's `sites` list holds it: three numbers a site.
pub fn flat(sites: &[Site]) -> Vec<f64> {
    sites.iter().flatten().copied().collect()
}
