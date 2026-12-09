//! The prin-rs and principia-ii charts as named presets: `config_stability`, `config_basin`, `shape`, `prho`, `plambda`
//! and `shape_pl`, each a plane `z₀ + (2s − 1)·q₁ + (2t − 1)·q₂` of the eight latent coordinates, its window baked into
//! `z₀` and `q` (the view's pan and zoom edit them as they edit any latent plane), and the chart that decodes it.
//!
//! **Slots** are this decoder's: `(z_α, z_β, z_q0…z_q3, z_μ1, z_μ2)`. The original app's ten slots are `z0 = β`, `z1 = α`,
//! `z2, z3` dead, `z4, z5 = p_ρ`, `z6, z7 = p_λ`, `z8, z9 = μ₁, μ₂`; the two angles are swapped on the way in and each
//! partner goes with its coordinate (the one place it matters is `shape_pl`: `β` with `p_λx`, `α` with `p_λy`).
//!
//! **Which chart decodes a plane.** The original's links differ from this crate's defaults in `α`, `β` and the masses
//! ([`kernel::chart::principia_ii`]), so a plane that sweeps one of them is [`Basis::PrincipiaII`], its coordinates the
//! original's; decoded as plain latent coordinates it would be another system. `prho` and `plambda` sweep momenta only,
//! whose link is the same, and sit at `z₀ = 0`, which every link decodes to the equilateral triangle at equal masses: they
//! are [`Basis::Latent`].
//!
//! **Orientation** (the first axis is horizontal): the original's `q₁` is horizontal, so `shape` is `β` across and `α`
//! up; prin-rs's own `preset_shape` is `(α, β)`, the transpose, and its `shape_pl` is `(e_α + e_pλy, e_β + e_pλx)`, the
//! same pairing with the axes exchanged. The presets follow the original (the names come from it). Both saved
//! configuration slices have `β` across and `α` up in both.
//!
//! **Windows.** The latent presets span `±`[`REFERENCE_LATENT_HALF`] along each basis vector, `z = z₀ + u·q̂₁ + v·q̂₂`,
//! `u, v ∈ [−3, 3]`, `q̂` as the original defines it (`shape_pl`'s are the sums, norm `√2`, not normalised). The two
//! configuration slices carry prin-rs's window rule exactly: centre `2·pan − 1 + zoom`, half-width `zoom`, in units of the
//! basis `mag·ê`. prin-rs flags that rule, a lower-left-corner reading of `pan`, as possibly a defect and keeps it; so
//! does this.
//!
//! **Not carried.** The collision radius `r_coll` and the escape distance `r_esc` of the two configuration slices are
//! recorded in their provenance: neither is a sim-key field, and the original's escape rule is not this crate's.

use crate::contract::sim_config::{Latent, Plane};
use ledger::constants::REFERENCE_LATENT_HALF;

/// The decoder's slot of `z_α`.
pub const ALPHA: usize = 0;
/// The decoder's slot of `z_β`.
pub const BETA: usize = 1;
/// The decoder's slot of `p_ρx` (`z_q0`); `p_ρy` follows.
pub const P_RHO: usize = 2;
/// The decoder's slot of `p_λx` (`z_q2`); `p_λy` follows.
pub const P_LAMBDA: usize = 4;

/// The chart that decodes a preset's plane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Basis {
    /// The latent chart, `kernel::chart::Latent`.
    Latent,
    /// The original's coordinates, `kernel::chart::PrincipiaII`.
    PrincipiaII,
}

/// The sim-key value a preset sets beside its plane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Overrides {
    /// The horizon `T`.
    pub horizon: f64,
}

/// One named preset.
#[derive(Clone, Debug, PartialEq)]
pub struct Preset {
    /// The name the switcher lists.
    pub name: &'static str,
    /// The chart that decodes the plane.
    pub basis: Basis,
    /// `z₀, q₁, q₂`, the window baked in, in `basis`'s coordinates.
    pub plane: Plane,
    /// What the horizontal and vertical axes are, in the original's words.
    pub axes: [&'static str; 2],
    /// The sim-key values the preset sets, where it sets any.
    pub overrides: Option<Overrides>,
    /// Where the numbers come from, one line each.
    pub provenance: &'static [&'static str],
}

/// `e_slot` scaled by `k`.
fn basis(slot: usize, k: f64) -> Latent {
    let mut v = [0.0; 8];
    v[slot] = k;
    v
}

/// The sum of two latent vectors.
fn plus(a: Latent, b: Latent) -> Latent {
    std::array::from_fn(|i| a[i] + b[i])
}

/// A latent plane at `z₀ = 0` spanning `±`[`REFERENCE_LATENT_HALF`] along `h` and `v`.
fn latent_plane(h: Latent, v: Latent) -> Plane {
    let half = REFERENCE_LATENT_HALF.number();
    Plane {
        z0: [0.0; 8],
        q1: h.map(|x| x * half),
        q2: v.map(|x| x * half),
    }
}

/// The original's saved Config-chart slice from its own ten-slot `z₀`, `zoom`, `pan` and `mag`: `z₀` moved to the
/// window's centre `2·pan − 1 + zoom` along `mag·ê_β` (horizontal) and `mag·ê_α` (vertical), `q` the half-width `zoom`.
fn config_slice(z_glsl: [f64; 10], zoom: f64, pan: [f64; 2], mag: f64) -> Plane {
    let mut z0 = [
        z_glsl[1], z_glsl[0], z_glsl[4], z_glsl[5], z_glsl[6], z_glsl[7], z_glsl[8], z_glsl[9],
    ];
    z0[BETA] += (2.0 * pan[0] - 1.0 + zoom) * mag;
    z0[ALPHA] += (2.0 * pan[1] - 1.0 + zoom) * mag;
    Plane {
        z0,
        q1: basis(BETA, zoom * mag),
        q2: basis(ALPHA, zoom * mag),
    }
}

/// The six presets, in the order the switcher lists them.
pub fn presets() -> [Preset; 6] {
    let e = |slot| basis(slot, 1.0);
    [
        Preset {
            name: "config_stability",
            basis: Basis::PrincipiaII,
            plane: config_slice(
                [
                    -0.098, 0.11, -0.034, 0.067, -0.093, -0.066, 0.027, -0.114, 0.107, -0.116,
                ],
                0.63763,
                [0.17512, 0.17727],
                1.0,
            ),
            axes: ["β", "α"],
            overrides: Some(Overrides { horizon: 50.0 }),
            provenance: &[
                "prin-rs 57a7f5e src/grid.rs config_stability: centre 2·pan − 1 + zoom, half = zoom, mag 1",
                "r_coll 0.005, r_esc 12 (not carried: no sim-key field)",
            ],
        },
        Preset {
            name: "config_basin",
            basis: Basis::PrincipiaII,
            plane: config_slice(
                [
                    0.006, -0.052, -0.063, 0.095, -0.024, -0.088, 0.036, -0.123, -0.029, -0.044,
                ],
                0.009_095_268_722_082_687,
                [0.315_439_696_369_407_33, 0.831_421_501_766_114_6],
                4.0,
            ),
            axes: ["β", "α"],
            overrides: Some(Overrides { horizon: 50.0 }),
            provenance: &[
                "prin-rs 57a7f5e src/grid.rs config_basin: centre 2·pan − 1 + zoom, half = zoom, mag 4",
                "r_coll 0.02, r_esc 5 (not carried: no sim-key field)",
            ],
        },
        Preset {
            name: "shape",
            basis: Basis::PrincipiaII,
            plane: latent_plane(e(BETA), e(ALPHA)),
            axes: ["β", "α"],
            overrides: None,
            provenance: &[
                "principia-ii state.ts shape: q₁ = e_β, q₂ = e_α; window ±3 (prin-rs Chart::default_half)",
                "prin-rs preset_shape is (α, β): the transpose",
            ],
        },
        Preset {
            name: "prho",
            basis: Basis::Latent,
            plane: latent_plane(e(P_RHO), e(P_RHO + 1)),
            axes: ["p_ρx", "p_ρy"],
            overrides: None,
            provenance: &[
                "principia-ii state.ts prho: q₁ = e_p_ρx, q₂ = e_p_ρy; window ±3",
                "constant configuration: every pixel one triangle released at another velocity",
            ],
        },
        Preset {
            name: "plambda",
            basis: Basis::Latent,
            plane: latent_plane(e(P_LAMBDA), e(P_LAMBDA + 1)),
            axes: ["p_λx", "p_λy"],
            overrides: None,
            provenance: &[
                "principia-ii state.ts plambda: q₁ = e_p_λx, q₂ = e_p_λy; window ±3",
                "constant configuration: every pixel one triangle released at another velocity",
            ],
        },
        Preset {
            name: "shape_pl",
            basis: Basis::PrincipiaII,
            plane: latent_plane(plus(e(BETA), e(P_LAMBDA)), plus(e(ALPHA), e(P_LAMBDA + 1))),
            axes: ["β + p_λx", "α + p_λy"],
            overrides: None,
            provenance: &[
                "principia-ii state.ts shape_pl: q₁ = e_β + e_p_λx, q₂ = e_α + e_p_λy, each of norm √2; window ±3",
                "prin-rs preset_shape_pl is (e_α + e_p_λy, e_β + e_p_λx): the same pairing, axes exchanged",
            ],
        },
    ]
}

/// The preset named `name`.
pub fn preset(name: &str) -> Option<Preset> {
    presets().into_iter().find(|p| p.name == name)
}
