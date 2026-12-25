//! Each registered chart's descriptors (chart_decoder_contract Part 5; chart_reference §5.1's charts; REQ-CHART-014):
//! the axes, slice and conventions, `system_image`, `has_feasibility_boundary`, `coupling` and annotation of every
//! chart in `kernel::chart`, and the Burrau family's two curves, `ν` and the acute angle `θ`, with their tangents.
//!
//! **The slices.** The latent chart holds its plane's orthogonal complement, the six directions `z₀` fixes. The shape
//! sphere holds `z₀`'s mass and momentum blocks (chart_reference §3, "The held values"); the invariant charts their
//! configuration and mass controls (§2). A mixed-axis chart holds its six other controls (§1.3). The ternary mass plot
//! holds the triangle at `ν₀` (§4.5), and the bifurcation strips the invariant they do not sweep, `L_z = 0` or `K`. A
//! mixed-axis chart with a lone energy-type axis holds the other upstream controls and the invariant it does not sweep,
//! with the seed; one with a mass ratio holds the other controls, the third body's mass its axis's residual (§2.1). An
//! energy chart under a mapping (`kernel::chart::Mapped`) declares its own chart's descriptors.
//!
//! **The conventions.** A Burrau rest start and the mass plot set every momentum 0; on the invariant charts and the
//! strips the construction's deterministic seed pins the momentum block's two DOF the two invariants leave
//! (chart_reference §2.2, R-82).
//!
//! **`system_image`** (R-27, R-104, R-157, R-544). The shape sphere's spherical map is bijective: the chart is the whole
//! sphere, each pixel its own system, θ's period and the poles its axis types (R-407), not a fold (R-544). Its
//! exponential map's value is its cap's, bijective whether or not the cap straddles the equator, its pixels on `r = π`
//! one system and past `r = π` the domain's end (R-503, R-544; REQ-CHART-075, REQ-CHART-078;
//! `kernel::chart::shape_sphere`). The `ν`-axis charts are `DoubleCover` where their
//! range reaches both leg orderings and bijective otherwise (`kernel::chart::burrau`); the acute-angle charts fold the
//! swap out and are bijective. Every other chart is bijective: its decode takes distinct points to distinct systems.

use kernel::burrau::System;
use kernel::chart::burrau::embed;
use kernel::chart::burrau_acute::nu_of;
use kernel::chart::mixed::{Coordinate, Quantity};
use kernel::chart::physical::{AxisE, AxisK, AxisKE, AxisLz, AxisVirial, EnergyAxis};
use kernel::chart::{
    BlockTouch, Burrau, BurrauThetaDeltaM, BurrauThetaK, BurrauThetaLz, Chart, EuclidPlane, FixedK,
    InvariantLE, InvariantLK, Isosceles, JacobiAc, Latent, Mapped, MassRatio, MassSimplex,
    MikkolaHietarinta, Mixed, MixedEnergy, MixedMassRatio, ShapeMap, ShapeSphere, SideRatio,
    SuvakovPlane, SystemImage, ThirdBody,
};

use super::axis::{
    no_blocks, union, AxisDescriptor, Block, CurveMeta, CurvePoint, InvariantMeta,
    InvariantQuantity, Repetition, Residual, COORDINATES,
};
use super::descriptor::{Authored, ChartDescriptor, Convention, Coupling, Frozen};
use crate::contract::sim_config::LATENT_DIM;

// ── The Burrau family's curves ─────────────────────────────────────────────────────────────────────────────────────

/// `γ(ν)`, the `ν` axis's embed: the normalised Burrau system at `a = 1 − ν²`, `b = 2ν`, `c = 1 + ν²`
/// (`kernel::chart::burrau::embed`; chart_reference §4.3) in the decoder's coordinates (§0.1, §0.2): `μ₁ = ln(m₁/m₀)`
/// and `μ₂ = ln(m₂/m₀)`, and with `ρ̃ = √μ_ρ·ρ`, `λ̃ = √μ_λ·λ` (`μ_ρ = m₀m₁/M₀₁`, `μ_λ = m₂·M₀₁`), `α = atan2(‖λ̃‖, ‖ρ̃‖)`,
/// the scale gauge `R̃ = 1` dividing out, and `β = atan2(λ̃_y, λ̃_x)`. The embed's `ρ` lies on `+x` and `λ_y > 0`, so
/// the canonical frame holds and `β ∈ (0, π)`.
///
/// Its `hypot`, `atan2` and `ln` round correctly (`crate::exact`), so the embed has the same bits on every platform.
pub fn nu_embed(nu: f64) -> CurvePoint {
    nu_embed_by(nu, &EXACT)
}

/// The maths [`nu_embed`] calls: `hypot`, `atan2` and `ln`.
struct EmbedMaths {
    hypot: fn(f64, f64) -> f64,
    atan2: fn(f64, f64) -> f64,
    ln: fn(f64) -> f64,
}

/// The correctly rounded ones.
const EXACT: EmbedMaths = EmbedMaths {
    hypot: crate::exact::hypot,
    atan2: crate::exact::atan2,
    ln: crate::exact::ln,
};

/// [`nu_embed`] through `f`: [`EXACT`] there, other maths in its test's control.
fn nu_embed_by(nu: f64, f: &EmbedMaths) -> CurvePoint {
    let System { m, rho, lambda, .. } = embed(nu);
    let m01 = m[0] + m[1];
    let (mu_rho, mu_lambda) = (m[0] * m[1] / m01, m[2] * m01);
    let rho_t = mu_rho.sqrt() * (f.hypot)(rho[0], rho[1]);
    let lambda_t = [mu_lambda.sqrt() * lambda[0], mu_lambda.sqrt() * lambda[1]];
    CurvePoint {
        alpha: (f.atan2)((f.hypot)(lambda_t[0], lambda_t[1]), rho_t),
        beta: (f.atan2)(lambda_t[1], lambda_t[0]),
        mu1: (f.ln)(m[1] / m[0]),
        mu2: (f.ln)(m[2] / m[0]),
    }
}

/// `γ'(ν)`, in closed form. On the embed `‖λ̃‖²/‖ρ̃‖² = 2ν/(1 − ν)`, so `tan α = √(2ν/(1 − ν))` and
/// `dα/dν = 1/((1 + ν)·√(2ν(1 − ν)))`; `λ_y/λ_x = −(1 + ν)/(1 − ν)` with `λ_x < 0`, so `β = 3π/4 − arctan ν` and
/// `dβ/dν = −1/(1 + ν²)`; `μ₁ = ln(2ν/(1 + ν²))` and `μ₂ = ln((1 − ν²)/(1 + ν²))`, so `dμ₁/dν = (1 − ν²)/(ν(1 + ν²))`
/// and `dμ₂/dν = −4ν/(1 − ν⁴)`.
pub fn nu_tangent(nu: f64) -> CurvePoint {
    let nn = nu * nu;
    CurvePoint {
        alpha: 1.0 / ((1.0 + nu) * (2.0 * nu * (1.0 - nu)).sqrt()),
        beta: -1.0 / (1.0 + nn),
        mu1: (1.0 - nn) / (nu * (1.0 + nn)),
        mu2: -4.0 * nu / (1.0 - nn * nn),
    }
}

/// `γ(ν(θ))`, the acute-angle axis's embed, `ν(θ) = cos θ/(1 + sin θ)` (`kernel::chart::burrau_acute::nu_of`).
pub fn theta_embed(theta: f64) -> CurvePoint {
    nu_embed(nu_of(theta))
}

/// `γ'(ν(θ))·ν'(θ)`, its tangent: `ν'(θ) = −1/(1 + sin θ)`.
pub fn theta_tangent(theta: f64) -> CurvePoint {
    let t = nu_tangent(nu_of(theta));
    let k = -1.0 / (1.0 + crate::exact::sin(theta));
    CurvePoint {
        alpha: t.alpha * k,
        beta: t.beta * k,
        mu1: t.mu1 * k,
        mu2: t.mu2 * k,
    }
}

/// The `ν` curve.
pub const NU_CURVE: CurveMeta = CurveMeta {
    parameter: "ν",
    embed: nu_embed,
    tangent: nu_tangent,
};

/// The acute-angle curve.
pub const THETA_CURVE: CurveMeta = CurveMeta {
    parameter: "θ",
    embed: theta_embed,
    tangent: theta_tangent,
};

// ── Shared pieces ──────────────────────────────────────────────────────────────────────────────────────────────────

/// The blocks a Burrau curve ties and every invariant reads: configuration and mass.
fn config_mass() -> BlockTouch {
    union(Block::Config.only(), Block::Mass.only())
}

/// An invariant axis solving into the momenta, reading the configuration and the masses (chart_reference §2.2: the
/// construction reads the potential `U` and `I` of the decoded configuration and masses).
fn invariant(name: &'static str, quantity: InvariantQuantity) -> AxisDescriptor {
    AxisDescriptor::invariant(
        name,
        InvariantMeta::new(quantity, Block::Momentum, config_mass()),
    )
}

/// The construction's deterministic seed, pinning the two momentum DOF two invariants leave.
fn seed() -> Convention {
    Convention {
        block: Block::Momentum,
        pins: 2,
        statement: "the invariant construction's deterministic seed (chart_reference §2.2, R-82)",
    }
}

/// The rest start: every momentum 0.
fn rest() -> Convention {
    Convention {
        block: Block::Momentum,
        pins: Block::Momentum.dof(),
        statement: "a rest start: every momentum 0",
    }
}

/// The coupling of a Burrau curve with a second axis writing `other`.
fn tied(other: BlockTouch) -> Coupling {
    let ties = config_mass();
    Coupling {
        ties,
        collisions: BlockTouch {
            config: ties.config & other.config,
            momentum: ties.momentum & other.momentum,
            mass: ties.mass & other.mass,
        },
    }
}

/// The coordinates `which` holds, frozen.
fn frozen(which: impl Fn(Coordinate) -> bool) -> Vec<Frozen> {
    COORDINATES
        .into_iter()
        .filter(|&c| which(c))
        .map(Frozen::Coordinate)
        .collect()
}

/// Every block: the latent plane's complement spans them all.
fn all_blocks() -> BlockTouch {
    union(config_mass(), Block::Momentum.only())
}

// ── The charts ─────────────────────────────────────────────────────────────────────────────────────────────────────

impl<P: Copy> Authored for Latent<P>
where
    f64: From<P>,
{
    /// The plane's two latent directions, kind 1, and its complement held: 2 swept + 6 frozen.
    fn descriptor(&self) -> ChartDescriptor {
        let wide = |q: [P; LATENT_DIM]| q.map(<f64 as From<P>>::from);
        ChartDescriptor {
            axes: [
                AxisDescriptor::raw_latent("q₁", wide(self.q1))
                    .repeating(Repetition::along(&wide(self.q1), Some(&wide(self.z0)))),
                AxisDescriptor::raw_latent("q₂", wide(self.q2))
                    .repeating(Repetition::along(&wide(self.q2), Some(&wide(self.z0)))),
            ],
            slice: vec![Frozen::Complement {
                touches: all_blocks(),
                dof: LATENT_DIM as u32 - 2,
            }],
            conventions: vec![],
            system_image: SystemImage::Bijective,
            has_feasibility_boundary: false,
            coupling: Coupling::none(),
            annotation: false,
        }
    }
}

impl<P> Authored for ShapeSphere<P>
where
    P: Copy,
    f64: From<P>,
    ShapeSphere<P>: Chart,
{
    /// The shape's two angles, kind 2 in the configuration, each the other's residual; `z₀`'s mass and momentum blocks
    /// held. The chart's own `system_image`, bijective on either map, the exponential map's its cap's (R-503, R-544).
    fn descriptor(&self) -> ChartDescriptor {
        let (h, v) = match self.map {
            ShapeMap::Spherical => ("θ, the azimuth", "φ, the polar angle"),
            ShapeMap::Exponential => (
                "the exponential map along e₁",
                "the exponential map along e₂",
            ),
        };
        let other = Residual {
            pins: 0,
            statement: "the configuration block's other DOF is the chart's other axis",
        };
        let [h_repeat, v_repeat] = Repetition::shape_sphere(self.map);
        ChartDescriptor {
            axes: [
                AxisDescriptor::derived(h, Block::Config, None, other).repeating(h_repeat),
                AxisDescriptor::derived(v, Block::Config, None, other).repeating(v_repeat),
            ],
            slice: frozen(|c| Block::of(c) != Block::Config),
            conventions: vec![],
            system_image: self.system_image(),
            has_feasibility_boundary: false,
            coupling: Coupling::none(),
            annotation: false,
        }
    }
}

impl<P> Authored for ThirdBody<P>
where
    ThirdBody<P>: Chart,
{
    /// Body 2's position `(ξ, η)`, kind 2 in the configuration, each the other's residual; the masses and `q̄` held.
    /// Bijective: the decode keeps `η`'s sign, so a pixel and its mirror are two systems.
    fn descriptor(&self) -> ChartDescriptor {
        let other = Residual {
            pins: 0,
            statement: "the configuration block's other DOF is the chart's other axis",
        };
        ChartDescriptor {
            axes: [
                AxisDescriptor::derived("ξ", Block::Config, None, other),
                AxisDescriptor::derived("η", Block::Config, None, other),
            ],
            slice: frozen(|c| Block::of(c) != Block::Config),
            conventions: vec![],
            system_image: SystemImage::Bijective,
            has_feasibility_boundary: false,
            coupling: Coupling::none(),
            annotation: false,
        }
    }
}

impl<P> Authored for SideRatio<P>
where
    SideRatio<P>: Chart,
{
    /// The side ratios `r₂₃/r₁₃` and `r₂₃/r₁₂`, the bodies counted from 1, kind 2 in the configuration, each the other's
    /// residual; the masses held. Bijective: the chart shows one of each mirror pair, the one with `η ≥ 0`.
    fn descriptor(&self) -> ChartDescriptor {
        let other = Residual {
            pins: 0,
            statement: "the configuration block's other DOF is the chart's other axis",
        };
        ChartDescriptor {
            axes: [
                AxisDescriptor::derived("r₂₃/r₁₃", Block::Config, None, other),
                AxisDescriptor::derived("r₂₃/r₁₂", Block::Config, None, other),
            ],
            slice: frozen(|c| Block::of(c) == Block::Mass),
            conventions: vec![Convention {
                block: Block::Momentum,
                pins: Block::Momentum.dof(),
                statement: "released from rest",
            }],
            system_image: SystemImage::Bijective,
            has_feasibility_boundary: false,
            coupling: Coupling::none(),
            annotation: false,
        }
    }
}

impl<P> Authored for MassRatio<P>
where
    MassRatio<P>: Chart,
{
    /// `log₁₀(m₁/m₀)` and `log₁₀(m₂/m₀)`, kind 2 in the mass block, each the other's residual; body 2's position and
    /// the speed fractions held. Bijective: the masses are the axes, and every finite pair is a system.
    fn descriptor(&self) -> ChartDescriptor {
        let other = Residual {
            pins: 0,
            statement: "the mass block's other DOF is the chart's other axis",
        };
        ChartDescriptor {
            axes: [
                AxisDescriptor::derived("log₁₀ m₁/m₀", Block::Mass, None, other),
                AxisDescriptor::derived("log₁₀ m₂/m₀", Block::Mass, None, other),
            ],
            slice: frozen(|c| Block::of(c) != Block::Mass),
            conventions: vec![Convention {
                block: Block::Momentum,
                pins: Block::Momentum.dof(),
                statement: "body 0 at rest, bodies 1 and 2 on the circular orbit each would have about body 0 alone",
            }],
            system_image: SystemImage::Bijective,
            has_feasibility_boundary: false,
            coupling: Coupling::none(),
            annotation: false,
        }
    }
}

impl<P> Authored for FixedK<P>
where
    FixedK<P>: Chart,
{
    /// Body 2's position `(ξ, η)` as `ThirdBody`'s, kind 2 in the configuration; the momentum block is the rigid
    /// rotation at the held `k`, pinned whole. Bijective: the window sits in `η ≥ 0`.
    fn descriptor(&self) -> ChartDescriptor {
        let other = Residual {
            pins: 0,
            statement: "the configuration block's other DOF is the chart's other axis",
        };
        ChartDescriptor {
            axes: [
                AxisDescriptor::derived("ξ", Block::Config, None, other),
                AxisDescriptor::derived("η", Block::Config, None, other),
            ],
            slice: frozen(|c| Block::of(c) != Block::Config),
            conventions: vec![Convention {
                block: Block::Momentum,
                pins: Block::Momentum.dof(),
                statement: "the rigid rotation v = ωJr at the held k, ω² = 2k|U|/I",
            }],
            system_image: SystemImage::Bijective,
            has_feasibility_boundary: true,
            coupling: Coupling::none(),
            annotation: false,
        }
    }
}

impl<P> Authored for Isosceles<P>
where
    Isosceles<P>: Chart,
{
    /// `Q₁ = √(1 − T/|U|)`, the virial coefficient solved into the momenta, and `P₁`, the pair's signed share of `|U|`
    /// along its line, kind 2 in the momenta; the configuration is the one shape of the section (the third body midway on
    /// the pair's line), frozen by the slice, and the mirror pins the momentum block's part off it.
    fn descriptor(&self) -> ChartDescriptor {
        let other = Residual {
            pins: 0,
            statement: "the momentum block's other DOF in the mirror is the chart's other axis",
        };
        ChartDescriptor {
            axes: [
                invariant("Q₁", InvariantQuantity::Q),
                AxisDescriptor::derived("P₁", Block::Momentum, None, other),
            ],
            slice: frozen(|c| Block::of(c) != Block::Momentum),
            conventions: vec![Convention {
                block: Block::Momentum,
                pins: 2,
                statement: "the mirror: p_ρ along the pair's line, p_λ across it",
            }],
            system_image: SystemImage::Bijective,
            has_feasibility_boundary: true,
            coupling: Coupling::none(),
            annotation: false,
        }
    }
}

impl<P> Authored for SuvakovPlane<P>
where
    SuvakovPlane<P>: Chart,
{
    /// The outer bodies' velocity `(p₁, p₂)`, both kind 2 in the momentum block, each pinning the Jacobi momentum of the
    /// inner pair at the fixed multiple `−(2 + m₃)/(1 + m₃)` of the outer one, so the plane's momentum is two
    /// numbers in four; the masses and the collinear configuration held. Bijective: a velocity and its negative are
    /// the time-reversed pair of systems.
    fn descriptor(&self) -> ChartDescriptor {
        let tied = Residual {
            pins: 1,
            statement:
                "the inner pair's Jacobi momentum is −(2 + m₃)/(1 + m₃) times the outer body's",
        };
        ChartDescriptor {
            axes: [
                AxisDescriptor::derived("p₁", Block::Momentum, None, tied),
                AxisDescriptor::derived("p₂", Block::Momentum, None, tied),
            ],
            slice: frozen(|c| Block::of(c) != Block::Momentum),
            conventions: vec![],
            system_image: SystemImage::Bijective,
            has_feasibility_boundary: false,
            coupling: Coupling::none(),
            annotation: false,
        }
    }
}

impl<P> Authored for MikkolaHietarinta<P>
where
    MikkolaHietarinta<P>: Chart,
{
    /// The start distance `R`, the virial coefficient solved into the momenta, and the polar angle `θ` of the
    /// mass-weighted momentum block, kind 2 in the momenta; the configuration is the one collinear point and pinned
    /// whole, and so is the momentum block's part off the line.
    fn descriptor(&self) -> ChartDescriptor {
        let other = Residual {
            pins: 0,
            statement: "the momentum block's other DOF along the line is the chart's other axis",
        };
        ChartDescriptor {
            axes: [
                invariant("R", InvariantQuantity::Q),
                AxisDescriptor::derived("θ", Block::Momentum, None, other),
            ],
            slice: frozen(|c| Block::of(c) != Block::Momentum),
            conventions: vec![
                Convention {
                    block: Block::Config,
                    pins: Block::Config.dof(),
                    statement: "the middle body midway between the outer two, on a line",
                },
                Convention {
                    block: Block::Momentum,
                    pins: 2,
                    statement: "p_ρ and p_λ along the line: every y momentum zero",
                },
            ],
            system_image: SystemImage::Bijective,
            has_feasibility_boundary: true,
            coupling: Coupling::none(),
            annotation: false,
        }
    }
}

impl<P> Authored for JacobiAc<P>
where
    JacobiAc<P>: Chart,
{
    /// `a`, kind 2 in the configuration with the collinear line `η = 0` its residual; `c`, kind 2 in the momentum
    /// block with the other three momentum DOF its residual (no momentum along the line, and the perpendicular
    /// partner `d = L − ac` at the held `L`); equal masses held. Bijective on `a > 0`, the paper's half-line.
    fn descriptor(&self) -> ChartDescriptor {
        ChartDescriptor {
            axes: [
                AxisDescriptor::derived(
                    "a",
                    Block::Config,
                    None,
                    Residual {
                        pins: 1,
                        statement: "collinear: the third body on the line of the pair, η = 0",
                    },
                ),
                AxisDescriptor::derived(
                    "c",
                    Block::Momentum,
                    None,
                    Residual {
                        pins: 3,
                        statement: "no momentum along the line, and d = L − ac at the held L",
                    },
                ),
            ],
            slice: frozen(|c| Block::of(c) == Block::Mass),
            conventions: vec![],
            system_image: SystemImage::Bijective,
            has_feasibility_boundary: false,
            coupling: Coupling::none(),
            annotation: false,
        }
    }
}

impl<P> Authored for Burrau<P>
where
    P: Copy,
    f64: From<P>,
{
    /// `ν`, kind 4 over configuration and mass, and `K`, kind 3; `L_z = 0` held and the seed.
    fn descriptor(&self) -> ChartDescriptor {
        let k = invariant("K", InvariantQuantity::K);
        ChartDescriptor {
            axes: [AxisDescriptor::curve("ν", config_mass(), NU_CURVE), k],
            slice: vec![Frozen::Held {
                quantity: "L_z = 0",
                block: Block::Momentum,
                dof: 1,
            }],
            conventions: vec![seed()],
            system_image: self.system_image(),
            has_feasibility_boundary: true,
            coupling: tied(k.touches()),
            annotation: false,
        }
    }
}

impl<P> Authored for EuclidPlane<P>
where
    P: Copy,
    f64: From<P>,
{
    /// `m` annotation-only and `ν`, kind 4; a rest start: 1 swept + 7 frozen.
    fn descriptor(&self) -> ChartDescriptor {
        ChartDescriptor {
            axes: [
                AxisDescriptor::annotation("m"),
                AxisDescriptor::curve("ν", config_mass(), NU_CURVE),
            ],
            slice: vec![],
            conventions: vec![rest()],
            system_image: self.system_image(),
            has_feasibility_boundary: false,
            coupling: tied(no_blocks()),
            annotation: true,
        }
    }
}

impl<P> Authored for BurrauThetaK<P>
where
    BurrauThetaK<P>: Chart,
{
    /// `θ`, kind 4, and `K`, kind 3; `L_z = 0` held and the seed.
    fn descriptor(&self) -> ChartDescriptor {
        let k = invariant("K", InvariantQuantity::K);
        ChartDescriptor {
            axes: [AxisDescriptor::curve("θ", config_mass(), THETA_CURVE), k],
            slice: vec![Frozen::Held {
                quantity: "L_z = 0",
                block: Block::Momentum,
                dof: 1,
            }],
            conventions: vec![seed()],
            system_image: SystemImage::Bijective,
            has_feasibility_boundary: true,
            coupling: tied(k.touches()),
            annotation: false,
        }
    }
}

impl<P> Authored for BurrauThetaLz<P>
where
    BurrauThetaLz<P>: Chart,
{
    /// `θ`, kind 4, and `L_z`, kind 3; `K` held and the seed.
    fn descriptor(&self) -> ChartDescriptor {
        let lz = invariant("L_z", InvariantQuantity::Lz);
        ChartDescriptor {
            axes: [AxisDescriptor::curve("θ", config_mass(), THETA_CURVE), lz],
            slice: vec![Frozen::Held {
                quantity: "K",
                block: Block::Momentum,
                dof: 1,
            }],
            conventions: vec![seed()],
            system_image: SystemImage::Bijective,
            has_feasibility_boundary: true,
            coupling: tied(lz.touches()),
            annotation: false,
        }
    }
}

impl<P> Authored for BurrauThetaDeltaM<P>
where
    BurrauThetaDeltaM<P>: Chart,
{
    /// `θ`, kind 4, and δm, kind 2 in the masses, which the curve ties too: a same-block collision, flagged. A rest
    /// start.
    fn descriptor(&self) -> ChartDescriptor {
        let dm = AxisDescriptor::derived(
            "δm",
            Block::Mass,
            None,
            Residual {
                pins: 0,
                statement: "the blend from the curve's Burrau masses toward m_target",
            },
        );
        ChartDescriptor {
            axes: [AxisDescriptor::curve("θ", config_mass(), THETA_CURVE), dm],
            slice: vec![],
            conventions: vec![rest()],
            system_image: SystemImage::Bijective,
            has_feasibility_boundary: false,
            coupling: tied(dm.touches()),
            annotation: false,
        }
    }
}

impl<P> Authored for InvariantLE<P>
where
    InvariantLE<P>: Chart,
{
    /// `L_z` and `E`, kind 3, solving jointly into the momenta; the configuration and mass controls held, the seed.
    fn descriptor(&self) -> ChartDescriptor {
        invariant_chart(invariant("E", InvariantQuantity::E))
    }
}

impl<P> Authored for InvariantLK<P>
where
    InvariantLK<P>: Chart,
{
    /// `L_z` and `K`, kind 3, as on `(L_z, E)`.
    fn descriptor(&self) -> ChartDescriptor {
        invariant_chart(invariant("K", InvariantQuantity::K))
    }
}

/// An invariant chart's descriptor: `L_z` horizontal, `vertical` vertical (chart_reference §2).
fn invariant_chart(vertical: AxisDescriptor) -> ChartDescriptor {
    ChartDescriptor {
        axes: [invariant("L_z", InvariantQuantity::Lz), vertical],
        slice: frozen(|c| Block::of(c) != Block::Momentum),
        conventions: vec![seed()],
        system_image: SystemImage::Bijective,
        has_feasibility_boundary: true,
        coupling: Coupling::none(),
        annotation: false,
    }
}

impl<P> Authored for MassSimplex<P>
where
    MassSimplex<P>: Chart,
{
    /// The two simplex coordinates, kind 2 in the masses, each the other's residual; the triangle at `ν₀` held, a
    /// rest start.
    fn descriptor(&self) -> ChartDescriptor {
        let other = Residual {
            pins: 0,
            statement: "the mass block's other DOF is the chart's other axis",
        };
        ChartDescriptor {
            axes: [
                AxisDescriptor::derived("m₁ = x", Block::Mass, None, other),
                AxisDescriptor::derived("y = (1 − x)·v", Block::Mass, None, other),
            ],
            slice: vec![Frozen::Held {
                quantity: "the Burrau triangle at ν₀",
                block: Block::Config,
                dof: Block::Config.dof(),
            }],
            conventions: vec![rest()],
            system_image: SystemImage::Bijective,
            has_feasibility_boundary: false,
            coupling: Coupling::none(),
            annotation: false,
        }
    }
}

/// A mixed chart's axis `Q`: its latent coordinate, kind 1, or its derived quantity, kind 2, setting its control.
fn mixed_axis<Q: Quantity>() -> AxisDescriptor {
    if Q::DERIVED {
        AxisDescriptor::derived(
            Q::NAME,
            Block::of(Q::COORDINATE),
            Some(Q::COORDINATE),
            Residual {
                pins: 0,
                statement: "the block's other controls: the slice's, or the chart's other axis",
            },
        )
    } else {
        AxisDescriptor::coordinate(Q::NAME, Q::COORDINATE)
    }
}

impl<H: Quantity, V: Quantity, P> Authored for Mixed<H, V, P>
where
    Mixed<H, V, P>: Chart,
{
    /// The two axes' coordinates swept, the other six controls held.
    fn descriptor(&self) -> ChartDescriptor {
        ChartDescriptor {
            axes: [mixed_axis::<H>(), mixed_axis::<V>()],
            slice: frozen(|c| c != H::COORDINATE && c != V::COORDINATE),
            conventions: vec![],
            system_image: SystemImage::Bijective,
            has_feasibility_boundary: false,
            coupling: Coupling::none(),
            annotation: false,
        }
    }
}

/// A kind-3 axis of a mixed-axis chart (`kernel::chart::physical`): its quantity, its name, and the invariant the chart
/// holds beside it. The virial ratio is kind 3 here and not in `kernel::chart::energy::Quantity::energy_type`, which
/// says only how the axis extends past its edges.
pub trait EnergyInvariant: EnergyAxis {
    /// The kind-3 quantity.
    const INVARIANT: InvariantQuantity;
    /// The axis's name.
    const NAME: &'static str;
    /// The held invariant, pinning one momentum DOF.
    const HELD: &'static str;
}

impl EnergyInvariant for AxisK {
    const INVARIANT: InvariantQuantity = InvariantQuantity::K;
    const NAME: &'static str = "K";
    const HELD: &'static str = "the chart's L_z";
}

impl EnergyInvariant for AxisKE {
    const INVARIANT: InvariantQuantity = InvariantQuantity::KE;
    const NAME: &'static str = "KE";
    const HELD: &'static str = "the chart's L_z";
}

impl EnergyInvariant for AxisE {
    const INVARIANT: InvariantQuantity = InvariantQuantity::E;
    const NAME: &'static str = "E";
    const HELD: &'static str = "the chart's L_z";
}

impl EnergyInvariant for AxisLz {
    const INVARIANT: InvariantQuantity = InvariantQuantity::Lz;
    const NAME: &'static str = "L_z";
    const HELD: &'static str = "the chart's K";
}

impl EnergyInvariant for AxisVirial {
    const INVARIANT: InvariantQuantity = InvariantQuantity::Q;
    const NAME: &'static str = "Q";
    const HELD: &'static str = "the chart's L_z";
}

impl<A: Quantity, V: EnergyInvariant, S, P> Authored for MixedEnergy<A, V, S, P>
where
    MixedEnergy<A, V, S, P>: Chart,
{
    /// `A`, kind 1 or 2, and the energy-type axis, kind 3 into the momenta; the other controls upstream held, the
    /// chart's held invariant and the seed pinning the momenta's other three DOF (chart_reference §2.1, §2.2).
    fn descriptor(&self) -> ChartDescriptor {
        let mut slice = frozen(|c| c != A::COORDINATE && Block::of(c) != Block::Momentum);
        slice.push(Frozen::Held {
            quantity: V::HELD,
            block: Block::Momentum,
            dof: 1,
        });
        ChartDescriptor {
            axes: [mixed_axis::<A>(), invariant(V::NAME, V::INVARIANT)],
            slice,
            conventions: vec![seed()],
            system_image: SystemImage::Bijective,
            has_feasibility_boundary: true,
            coupling: Coupling::none(),
            annotation: false,
        }
    }
}

impl<A: Quantity, S, P> Authored for MixedMassRatio<A, S, P>
where
    MixedMassRatio<A, S, P>: Chart,
{
    /// `A`, kind 1 or 2, and the mass ratio, kind 2 in the masses, its residual the third body's mass held; the other
    /// controls held (R-506 W3).
    fn descriptor(&self) -> ChartDescriptor {
        let ratio = AxisDescriptor::derived(
            "q = m_b/m_a",
            Block::Mass,
            None,
            Residual {
                pins: 1,
                statement: "the third body's mass m_c, held at the slice centre's",
            },
        );
        ChartDescriptor {
            axes: [mixed_axis::<A>(), ratio],
            slice: frozen(|c| c != A::COORDINATE && Block::of(c) != Block::Mass),
            conventions: vec![],
            system_image: SystemImage::Bijective,
            has_feasibility_boundary: false,
            coupling: Coupling::none(),
            annotation: false,
        }
    }
}

impl<C: Authored, S> Authored for Mapped<C, S>
where
    Mapped<C, S>: Chart,
{
    /// The chart's own: a mapping changes what an axis's `[0, 1]` reaches, not what it pins (R-471 E2).
    fn descriptor(&self) -> ChartDescriptor {
        self.chart.descriptor()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `ν` and the correctly rounded embed there, `(α, β, μ₁, μ₂)` as bits, each step's exact value from mpmath. At `0.01`
    /// and `0.3`, the curve tilt's centre, macOS's own `hypot` gives `α` an ulp off (measured on an M3 Pro); at `0.3` the
    /// pinned libm's does too.
    const EMBEDS: [(f64, [u64; 4]); 2] = [
        (
            0.01,
            [
                0x3fc2_1273_c5df_de7d,
                0x4002_c501_caa8_02d7,
                0xc00f_4c07_24c6_285f,
                0xbf2a_36e2_ec93_94c1,
            ],
        ),
        (
            0.3,
            [
                0x3fe7_e697_e0d5_1e19,
                0x4000_8495_326f_4bf2,
                0xbfe3_1aa6_b4e1_13d9,
                0xbfc7_1a3e_3b7f_0904,
            ],
        ),
    ];

    /// Panics unless `embed` at each `ν` of [`EMBEDS`] is its bits.
    fn check(embed: impl Fn(f64) -> CurvePoint) {
        for (nu, want) in EMBEDS {
            let p = embed(nu);
            let got = [p.alpha, p.beta, p.mu1, p.mu2].map(f64::to_bits);
            assert!(
                got == want,
                "the nu curve's embed is not correctly rounded at {nu}: {got:x?}, want {want:x?}"
            );
        }
    }

    /// The control's maths: on macOS the platform's own; elsewhere, where it may be exact here, the pinned libm's.
    #[cfg(feature = "controls")]
    const INEXACT: EmbedMaths = if cfg!(target_os = "macos") {
        EmbedMaths {
            hypot: f64::hypot,
            atan2: f64::atan2,
            ln: f64::ln,
        }
    } else {
        EmbedMaths {
            hypot: libm::hypot,
            atan2: libm::atan2,
            ln: libm::log,
        }
    };

    /// **The criterion**, written before the run: the `ν` curve's embed at each `ν` of [`EMBEDS`] is its bits exactly,
    /// on every platform.
    #[test]
    fn nu_embed_exact_bits() {
        check(nu_embed);
    }

    validation::negative_control!(
        nu_embed_exact_bits,
        "the platform's maths in the nu curve's embed (macOS), or the pinned libm's (elsewhere)",
        expected = "the nu curve's embed is not correctly rounded",
        check(|nu| nu_embed_by(nu, &INEXACT))
    );
}
