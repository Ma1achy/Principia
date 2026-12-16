//! The chart side of the field's seam: what decodes a sample's chart point.
//!
//! The march above the dispatch asks a [`Decode`] for a sample's IC and knows no chart. [`Held`] is the chart a sim key
//! names ([`crate::contract::sim_config::ChartId`]) at f32, the precision the GPU's uniform reads; every
//! [`SliceChart`] decodes by the CPU's f64 evaluation of the widened parameters ([`decode_held_with`]), under the key's
//! held `L_z` where it names one; with none, a rest start stays at rest.
//!
//! **One window.** The sim key's window is the one window on the chart's own coordinates. The third-body chart is built
//! with its own window the identity (centre and half `½`: `ξ = u`, `η = v` exactly in f64), so the key's window alone
//! places a sample on the `(ξ, η)` plane. Don't give the chart a window of its own as well: the two would compose.

use kernel::chart::invariant::Invariant;
use kernel::chart::{
    BurrauThetaDeltaM, BurrauThetaK, BurrauThetaLz, InvariantLE, Latent, MassSimplex, SuvakovPlane,
    ThirdBody,
};
use kernel::generated::links::Defaults;
use kernel::stage::decode::DecodeOut;

use super::FieldError;
use crate::chart_validate::validate_holds;
use crate::contract::sim_config::{ChartId, SimConfig};
use crate::decode_dispatch::decode_held_with;
use crate::first_slice::SliceChart;

/// What decodes a chart point `uv` to the IC the field marches, at f64.
pub trait Decode: Send + Sync {
    /// The decode at `uv` under `key` (its kernel variant and the chart's held `L_z` are read).
    fn decode(&self, uv: [f64; 2], key: &SimConfig) -> Result<DecodeOut<f64>, FieldError>;
}

impl<C: SliceChart + Send + Sync> Decode for C {
    fn decode(&self, uv: [f64; 2], key: &SimConfig) -> Result<DecodeOut<f64>, FieldError> {
        decode_held_with::<C, Defaults>(self, uv, key, None, key.chart.lz_star.map(narrowed))
            .map_err(|e| FieldError::Decode(e.0))
    }
}

/// The held `L_z` as the GPU's uniform carries it, an f32 widened back: the CPU and the dispatch hold one number.
fn narrowed(lz: f64) -> f64 {
    f64::from(lz as f32)
}

/// The third-body plane at rest with `masses`, held at f32 with its own window the identity.
pub fn third_body(masses: [f64; 3]) -> ThirdBody<f32> {
    ThirdBody {
        m: masses.map(|x| x as f32),
        q: [0.0; 4],
        centre: [0.5; 2],
        half: [0.5; 2],
    }
}

/// The Šuvakov plane at middle mass `m3`, held at f32 with its own window the identity: the chart's `(p₁, p₂)` is the
/// view's `(u, v)`, and the key's window alone places a sample on the velocity plane.
pub fn suvakov_plane(m3: f64) -> SuvakovPlane<f32> {
    SuvakovPlane {
        m3: m3 as f32,
        centre: [0.5; 2],
        half: [0.5; 2],
    }
}

/// The chart a sim key names, at f32.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Held {
    /// The latent chart of the key's plane.
    Latent(Latent<f32>),
    /// The `(L_z, E)` chart over one frozen shape.
    InvariantLe(InvariantLE<f32>),
    /// The mass simplex at one Burrau shape.
    MassSimplex(MassSimplex<f32>),
    /// The third-body plane at rest.
    ThirdBody(ThirdBody<f32>),
    /// The Šuvakov plane at one middle mass.
    SuvakovPlane(SuvakovPlane<f32>),
    /// The acute-angle Burrau chart `Φ_θ,K`.
    BurrauThetaK(BurrauThetaK<f32>),
    /// `Φ_θ,L_z`.
    BurrauThetaLz(BurrauThetaLz<f32>),
    /// The δm strip.
    BurrauThetaDeltaM(BurrauThetaDeltaM<f32>),
}

impl Held {
    /// The chart `sim` names, each parameter rounded once to f32; an error for a third-body key whose masses are not
    /// positive, finite and summing to 1 (one spelling per sim: [`ChartId::third_body`] normalises).
    pub fn of(sim: &SimConfig) -> Result<Self, FieldError> {
        let narrow = |x: f64| x as f32;
        Ok(match sim.chart.id {
            ChartId::Latent => Held::Latent(super::latent(sim)),
            ChartId::InvariantLe {
                z_cfg,
                z_mass,
                k_max,
                gamma_k,
            } => Held::InvariantLe(InvariantLE(Invariant {
                z_cfg: z_cfg.map(narrow),
                z_mass: z_mass.map(narrow),
                k_max: narrow(k_max),
                gamma_k: narrow(gamma_k),
            })),
            ChartId::MassSimplex { nu0, eps_m } => Held::MassSimplex(MassSimplex {
                nu0: narrow(nu0),
                eps_m: narrow(eps_m),
            }),
            ChartId::ThirdBody { masses } => {
                // A normalised key sums to 1 to the rounding of its own division, a few ulps; a ratio like 3:4:5 is
                // refused, so two spellings of one system are never two keys.
                let sum = masses[0] + masses[1] + masses[2];
                let positive = masses.iter().all(|m| m.is_finite() && *m > 0.0);
                if !positive || (sum - 1.0).abs() > 4.0 * f64::EPSILON {
                    return Err(FieldError::Decode(format!(
                        "the third-body masses {masses:?} are not positive and normalised to sum 1"
                    )));
                }
                Held::ThirdBody(third_body(masses))
            }
            ChartId::SuvakovPlane { m3 } => {
                if ChartId::suvakov_plane(m3).is_none() || !(m3 as f32).is_normal() {
                    return Err(FieldError::Decode(format!(
                        "the Šuvakov plane's middle mass {m3} is not positive and normal at f32"
                    )));
                }
                Held::SuvakovPlane(suvakov_plane(m3))
            }
            ChartId::BurrauThetaK {
                theta_range,
                k_max,
                gamma_k,
            } => Held::BurrauThetaK(BurrauThetaK {
                theta_range: theta_range.map(narrow),
                k_max: narrow(k_max),
                gamma_k: narrow(gamma_k),
            }),
            ChartId::BurrauThetaLz {
                theta_range,
                k,
                lz_fraction,
            } => Held::BurrauThetaLz(BurrauThetaLz {
                theta_range: theta_range.map(narrow),
                k: narrow(k),
                lz_fraction: narrow(lz_fraction),
            }),
            ChartId::BurrauThetaDeltaM {
                theta_range,
                m_target,
            } => Held::BurrauThetaDeltaM(BurrauThetaDeltaM {
                theta_range: theta_range.map(narrow),
                m_target: m_target.map(narrow),
            }),
        })
    }

    /// The refusal of the key's held `L_z` on this chart, raised once where the field is made rather than at each sample:
    /// a chart with `L_z` as an axis takes none, and a target must be finite.
    pub fn check_hold(&self, lz_star: Option<f64>) -> Result<(), FieldError> {
        let refused = |r: crate::chart_validate::Refusal| FieldError::Decode(r.to_string());
        match self {
            Held::Latent(c) => validate_holds(c, None, lz_star),
            Held::InvariantLe(c) => validate_holds(c, None, lz_star),
            Held::MassSimplex(c) => validate_holds(c, None, lz_star),
            Held::ThirdBody(c) => validate_holds(c, None, lz_star),
            Held::SuvakovPlane(c) => validate_holds(c, None, lz_star),
            Held::BurrauThetaK(c) => validate_holds(c, None, lz_star),
            Held::BurrauThetaLz(c) => validate_holds(c, None, lz_star),
            Held::BurrauThetaDeltaM(c) => validate_holds(c, None, lz_star),
        }
        .map_err(refused)
    }

    /// The latent chart, where the key names it.
    pub fn latent(&self) -> Option<&Latent<f32>> {
        match self {
            Held::Latent(c) => Some(c),
            _ => None,
        }
    }
}

impl Decode for Held {
    fn decode(&self, uv: [f64; 2], key: &SimConfig) -> Result<DecodeOut<f64>, FieldError> {
        match self {
            Held::Latent(c) => c.decode(uv, key),
            Held::InvariantLe(c) => c.decode(uv, key),
            Held::MassSimplex(c) => c.decode(uv, key),
            Held::ThirdBody(c) => c.decode(uv, key),
            Held::SuvakovPlane(c) => c.decode(uv, key),
            Held::BurrauThetaK(c) => c.decode(uv, key),
            Held::BurrauThetaLz(c) => c.decode(uv, key),
            Held::BurrauThetaDeltaM(c) => c.decode(uv, key),
        }
    }
}
