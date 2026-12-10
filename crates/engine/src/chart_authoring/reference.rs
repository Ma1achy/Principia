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

use crate::contract::set_field::SimField;
use crate::contract::sim_config::{Chart, ChartId, Horizon, Latent, Plane, SimConfig, Window};
use kernel::chart::mixed::Coordinate;
use ledger::constants::REFERENCE_LATENT_HALF;

/// The decoder's slot of `z_α`.
pub const ALPHA: usize = Coordinate::ZAlpha as usize;
/// The decoder's slot of `z_β`.
pub const BETA: usize = Coordinate::ZBeta as usize;
/// The decoder's slot of `p_ρx` (`z_q0`); `p_ρy` follows.
pub const P_RHO: usize = Coordinate::ZQ0 as usize;
/// The decoder's slot of `p_λx` (`z_q2`); `p_λy` follows.
pub const P_LAMBDA: usize = Coordinate::ZQ2 as usize;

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

impl Preset {
    /// The chart the sim key names for this preset's plane.
    pub fn chart_id(&self) -> ChartId {
        match self.basis {
            Basis::Latent => ChartId::Latent,
            Basis::PrincipiaII => ChartId::PrincipiaII,
        }
    }

    /// The edits that put `sim` on this preset, one command: the chart (its axes' mappings kept, the window the unit
    /// square both bases read, no held `L_z`), the plane, and the horizon where the preset sets one. The plane goes in
    /// as `z₀` and the basis, the two edits a pan and a zoom make, so the view edits it afterwards as it edits any
    /// plane.
    pub fn edits(&self, sim: &SimConfig) -> Vec<SimField> {
        let mut edits = vec![
            SimField::Chart(Chart {
                id: self.chart_id(),
                window: Window::SQUARE,
                mapping: sim.chart.mapping,
                lz_star: None,
            }),
            SimField::Z0(self.plane.z0),
            SimField::Basis {
                q1: self.plane.q1,
                q2: self.plane.q2,
            },
        ];
        if let Some(o) = self.overrides {
            edits.push(SimField::Horizon(Horizon { t: o.horizon }));
        }
        edits
    }

    /// Whether `sim` is on this preset exactly: its chart and its plane.
    pub fn is_on(&self, sim: &SimConfig) -> bool {
        sim.chart.id == self.chart_id() && sim.plane == self.plane
    }
}

/// The preset `sim` is on, if any: a pan, a zoom or a tilt leaves it.
pub fn of(sim: &SimConfig) -> Option<Preset> {
    presets().into_iter().find(|p| p.is_on(sim))
}

#[cfg(test)]
mod tests {
    use super::*;
    use kernel::chart::{ChartDecode, Latent as LatentChart, PrincipiaII};
    use kernel::decode::Ic;
    use kernel::encode::by_kind::{ByKind, Coord};
    use kernel::encode::encode_at;
    use kernel::generated::links::{Defaults, LinkParams};

    /// Each preset decoded by prin-rs itself (commit 57a7f5e, `decode_state` on its own `Chart` of the same name) at two
    /// points `(u, v)` of the view, `u` along the first axis: the three masses, the six positions and the six momenta.
    /// prin-rs's `shape` and `shape_pl` take `(α, β)`, so its coordinates are this table's `(v, u)`.
    const PRIN_RS: [(&str, f64, f64, [f64; 15]); 12] = [
        (
            "shape",
            0.2,
            0.7,
            [
                0.3333333333333333,
                0.3333333333333333,
                0.3333333333333333,
                -1.056172987799276,
                -0.2818477398987855,
                -0.1238793943370109,
                -0.2818477398987855,
                1.180052382136287,
                0.5636954797975711,
                0.0,
                0.0,
                0.0,
                0.0,
                0.0,
                0.0,
            ],
        ),
        (
            "prho",
            0.2,
            0.7,
            [
                0.3333333333333333,
                0.3333333333333333,
                0.3333333333333333,
                -0.8660254037844388,
                -0.49999999999999994,
                0.8660254037844388,
                -0.49999999999999994,
                6.123233995736766e-17,
                1.0,
                1.4325957403980487,
                -1.07409913399607,
                -1.4325957403980487,
                1.07409913399607,
                0.0,
                0.0,
            ],
        ),
        (
            "plambda",
            0.2,
            0.7,
            [
                0.3333333333333333,
                0.3333333333333333,
                0.3333333333333333,
                -0.8660254037844388,
                -0.49999999999999994,
                0.8660254037844388,
                -0.49999999999999994,
                6.123233995736766e-17,
                1.0,
                0.7162978701990244,
                -0.537049566998035,
                0.7162978701990244,
                -0.537049566998035,
                -1.4325957403980487,
                1.07409913399607,
            ],
        ),
        (
            "shape_pl",
            0.2,
            0.7,
            [
                0.3333333333333333,
                0.3333333333333333,
                0.3333333333333333,
                -1.056172987799276,
                -0.2818477398987855,
                -0.1238793943370109,
                -0.2818477398987855,
                1.180052382136287,
                0.5636954797975711,
                0.7162978701990244,
                -0.5370495669980351,
                0.7162978701990244,
                -0.5370495669980351,
                -1.4325957403980487,
                1.0740991339960702,
            ],
        ),
        (
            "config_stability",
            0.2,
            0.7,
            [
                0.32734647528749733,
                0.42763252570487004,
                0.2450209990076325,
                -0.968985662872893,
                -0.41953315901825217,
                0.44648369083665357,
                -0.41953315901825217,
                0.5153153952454378,
                1.2927003259378007,
                0.08122698346185576,
                0.1153511154960469,
                -0.10822534333142131,
                -0.0014744172555589546,
                0.026998359869565558,
                -0.11387669824048796,
            ],
        ),
        (
            "config_basin",
            0.2,
            0.7,
            [
                0.35386699631074975,
                0.3291212442760686,
                0.31701175941318166,
                -0.7294381935957257,
                -0.3772153044522589,
                -0.37466982342538413,
                -0.3772153044522589,
                1.2032231919301333,
                0.8126941965407631,
                0.005348693563477516,
                0.15159127357280303,
                -0.04134480606729613,
                -0.028746111572611456,
                0.03599611250381862,
                -0.12284516200019156,
            ],
        ),
        (
            "shape",
            0.85,
            0.35,
            [
                0.3333333333333333,
                0.3333333333333333,
                0.3333333333333333,
                -0.7844234873067204,
                -0.1087081050911853,
                1.3937393209489752,
                -0.1087081050911853,
                -0.6093158336422551,
                0.21741621018237062,
                0.0,
                0.0,
                0.0,
                0.0,
                0.0,
                0.0,
            ],
        ),
        (
            "prho",
            0.85,
            0.35,
            [
                0.3333333333333333,
                0.3333333333333333,
                0.3333333333333333,
                -0.8660254037844388,
                -0.49999999999999994,
                0.8660254037844388,
                -0.49999999999999994,
                6.123233995736766e-17,
                1.0,
                -1.5636127152175483,
                0.8437980105000161,
                1.5636127152175483,
                -0.8437980105000161,
                0.0,
                0.0,
            ],
        ),
        (
            "plambda",
            0.85,
            0.35,
            [
                0.3333333333333333,
                0.3333333333333333,
                0.3333333333333333,
                -0.8660254037844388,
                -0.49999999999999994,
                0.8660254037844388,
                -0.49999999999999994,
                6.123233995736766e-17,
                1.0,
                -0.7818063576087741,
                0.42189900525000806,
                -0.7818063576087741,
                0.42189900525000806,
                1.5636127152175483,
                -0.8437980105000161,
            ],
        ),
        (
            "shape_pl",
            0.85,
            0.35,
            [
                0.3333333333333333,
                0.3333333333333333,
                0.3333333333333333,
                -0.7844234873067204,
                -0.1087081050911853,
                1.3937393209489752,
                -0.1087081050911853,
                -0.6093158336422551,
                0.21741621018237062,
                -0.7818063576087741,
                0.4218990052500081,
                -0.7818063576087741,
                0.4218990052500081,
                1.5636127152175483,
                -0.8437980105000162,
            ],
        ),
        (
            "config_stability",
            0.85,
            0.35,
            [
                0.32734647528749733,
                0.42763252570487004,
                0.2450209990076325,
                -0.8593822433314104,
                -0.3761733154509122,
                0.8356553158211385,
                -0.3761733154509122,
                -0.3103311363191614,
                1.1590963837767618,
                0.08122698346185576,
                0.1153511154960469,
                -0.10822534333142131,
                -0.0014744172555589546,
                0.026998359869565558,
                -0.11387669824048796,
            ],
        ),
        (
            "config_basin",
            0.85,
            0.35,
            [
                0.35386699631074975,
                0.3291212442760686,
                0.31701175941318166,
                -0.7230709866099445,
                -0.3898888190538512,
                -0.36271328433263555,
                -0.3898888190538512,
                1.1837024793677882,
                0.8399987402454372,
                0.005348693563477516,
                0.15159127357280303,
                -0.04134480606729613,
                -0.028746111572611456,
                0.03599611250381862,
                -0.12284516200019156,
            ],
        ),
    ];

    /// The chart of `preset` decoded at `(u, v)`, at f64.
    fn decoded(p: &Preset, u: f64, v: f64) -> Ic<f64> {
        let (z0, q1, q2) = (p.plane.z0, p.plane.q1, p.plane.q2);
        match p.basis {
            Basis::Latent => {
                LatentChart { z0, q1, q2 }
                    .decode_at::<Defaults, f64>(u, v)
                    .ic
            }
            Basis::PrincipiaII => {
                PrincipiaII { z0, q1, q2 }
                    .decode_at::<Defaults, f64>(u, v)
                    .ic
            }
        }
    }

    /// The state as prin-rs's table lists it.
    fn flat(ic: &Ic<f64>) -> [f64; 15] {
        let mut f = [0.0; 15];
        f[..3].copy_from_slice(&ic.m);
        for i in 0..3 {
            f[3 + 2 * i..5 + 2 * i].copy_from_slice(&ic.r[i]);
            f[9 + 2 * i..11 + 2 * i].copy_from_slice(&ic.p[i]);
        }
        f
    }

    /// The preset `name` after `edit`.
    #[cfg(feature = "controls")]
    fn edited(name: &str, edit: impl Fn(&mut Preset)) -> Preset {
        let mut p = preset(name).expect("a preset");
        edit(&mut p);
        p
    }

    /// **The criterion**, written before the run: at each table point, each preset's decode is prin-rs's own to 1e-12
    /// in every one of the 15 numbers (the kernel chart matched the independent port of the shader to 1e-12; the
    /// presets add only the plane).
    fn matches_prin_rs(of: impl Fn(&str) -> Preset) {
        for (name, u, v, want) in PRIN_RS {
            let got = flat(&decoded(&of(name), u, v));
            for k in 0..15 {
                assert!(
                    (got[k] - want[k]).abs() < 1e-12,
                    "{name} at ({u}, {v}) is not prin-rs's: number {k} is {}, want {}",
                    got[k],
                    want[k]
                );
            }
        }
    }

    #[test]
    fn presets_decode_as_prin_rs_does() {
        matches_prin_rs(|n| preset(n).expect("a preset"));
    }

    validation::negative_control!(
        presets_decode_as_prin_rs_does,
        "the horizontal and vertical axes of every preset exchanged",
        expected = "is not prin-rs's",
        matches_prin_rs(|n| edited(n, |p| std::mem::swap(&mut p.plane.q1, &mut p.plane.q2)))
    );

    validation::negative_control!(
        presets_decode_as_prin_rs_does_the_partners,
        "shape_pl's partners crossed: q₁ = e_β + e_p_λy and q₂ = e_α + e_p_λx",
        expected = "is not prin-rs's",
        matches_prin_rs(|n| edited(n, |p| {
            if n == "shape_pl" {
                let half = REFERENCE_LATENT_HALF.number();
                p.plane.q1 = plus(basis(BETA, half), basis(P_LAMBDA + 1, half));
                p.plane.q2 = plus(basis(ALPHA, half), basis(P_LAMBDA, half));
            }
        }))
    );

    validation::negative_control!(
        presets_decode_as_prin_rs_does_the_basis,
        "the original's coordinates read as plain latent ones",
        expected = "is not prin-rs's",
        matches_prin_rs(|n| edited(n, |p| p.basis = Basis::Latent))
    );

    /// **The criterion**, written before the run: the windows are prin-rs's. Each latent preset spans `±3` along its
    /// basis vectors (not `±1`); the two configuration slices sit at the centre `2·pan − 1 + zoom` of the saved view, in
    /// units of `mag`, with half-width `zoom·mag`: `(−0.01213, −0.00783)` and half `0.63763` for `config_stability`,
    /// `(−0.36003, 0.67194)` and half `0.0090953` at `mag` 4 for `config_basin`, each to the five places prin-rs
    /// prints.
    fn windows(half: f64) {
        for name in ["shape", "prho", "plambda"] {
            let p = preset(name).expect("a preset");
            let norm = |q: Latent| q.iter().map(|x| x * x).sum::<f64>().sqrt();
            assert!(
                (norm(p.plane.q1) - half).abs() < 1e-12 && (norm(p.plane.q2) - half).abs() < 1e-12,
                "{name}'s half-width is not {half}"
            );
            assert_eq!(p.plane.z0, [0.0; 8], "{name} is centred on the origin");
        }
        let p = preset("shape_pl").expect("a preset");
        let norm = |q: Latent| q.iter().map(|x| x * x).sum::<f64>().sqrt();
        assert!(
            (norm(p.plane.q1) - half * 2f64.sqrt()).abs() < 1e-12,
            "shape_pl's directions are the sums, of norm √2 times the half-width {half}"
        );
        // (name, saved z₀ β, saved z₀ α, mag, centre β, centre α, half-width in `mag` units)
        for (name, zb, za, mag, cb, ca, zoom) in [
            (
                "config_stability",
                -0.098,
                0.11,
                1.0,
                -0.01213,
                -0.00783,
                0.63763,
            ),
            (
                "config_basin",
                0.006,
                -0.052,
                4.0,
                -0.36003,
                0.67194,
                0.0090953,
            ),
        ] {
            let p = preset(name).expect("a preset");
            assert!(
                (p.plane.z0[BETA] - (zb + cb * mag)).abs() < 5e-5 * mag,
                "{name}'s centre in β is {}",
                p.plane.z0[BETA]
            );
            assert!(
                (p.plane.z0[ALPHA] - (za + ca * mag)).abs() < 5e-5 * mag,
                "{name}'s centre in α is {}",
                p.plane.z0[ALPHA]
            );
            assert!(
                (p.plane.q1[BETA] - zoom * mag).abs() < 1e-7 * mag,
                "{name}'s half-width is {}",
                p.plane.q1[BETA]
            );
        }
    }

    #[test]
    fn windows_are_prin_rs() {
        windows(3.0);
        assert_eq!(REFERENCE_LATENT_HALF.number(), 3.0);
    }

    validation::negative_control!(
        windows_are_prin_rs,
        "a unit half-width in place of prin-rs's 3",
        expected = "half-width is not 1",
        windows(1.0)
    );

    /// **The criterion**, written before the run: `prho` and `plambda` decode one configuration and one set of masses
    /// at every pixel, the momenta alone moving, so the distinct pixels are told apart by their momenta (position keys
    /// would call the whole picture one point); `shape`, which moves the configuration, fails the same check.
    fn constant_configuration(name: &str) {
        let p = preset(name).expect("a preset");
        let at = |u, v| decoded(&p, u, v);
        let (a, b) = (at(0.2, 0.7), at(0.85, 0.35));
        assert!(
            a.m == b.m && a.r == b.r,
            "{name} moves the configuration: its pixels are not one triangle"
        );
        assert!(a.p != b.p, "{name}'s pixels do not differ in momentum");
    }

    #[test]
    fn velocity_slices_hold_the_configuration() {
        constant_configuration("prho");
        constant_configuration("plambda");
    }

    validation::negative_control!(
        velocity_slices_hold_the_configuration,
        "the shape slice, which moves the configuration, in place of plambda",
        expected = "moves the configuration",
        constant_configuration("shape")
    );

    /// **The criterion**, written before the run: forward(inverse(x)) = x. Encoding a preset's own decode at `(u, v)`
    /// places it back at `(u, v)` to 1e-9 at f64, on all six presets and two points each.
    fn round_trip(encode_as: impl Fn(Basis) -> Basis) {
        for (name, u, v, _) in PRIN_RS {
            let p = preset(name).expect("a preset");
            let ic = decoded(&p, u, v);
            let enc = encode_at::<Defaults, f64>(&ic, &LinkParams::DEFAULT);
            let (z0, q1, q2) = (p.plane.z0, p.plane.q1, p.plane.q2);
            let at = match encode_as(p.basis) {
                Basis::Latent => LatentChart { z0, q1, q2 }.coords::<Defaults, f64>(&enc),
                Basis::PrincipiaII => PrincipiaII { z0, q1, q2 }.coords::<Defaults, f64>(&enc),
            };
            for (k, want) in [u, v].into_iter().enumerate() {
                let Coord::At(got) = at[k] else {
                    panic!("{name} at ({u}, {v}) is not placed on axis {k}");
                };
                assert!(
                    (got - want).abs() < 1e-9,
                    "{name} comes back at {got} on axis {k}, not {want}"
                );
            }
        }
    }

    #[test]
    fn presets_round_trip() {
        round_trip(|b| b);
    }

    validation::negative_control!(
        presets_round_trip,
        "the original's coordinates read back as plain latent ones: the encode is by the wrong chart's links",
        expected = "comes back at",
        round_trip(|_| Basis::Latent)
    );
}
