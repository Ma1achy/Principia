//! The chart side of the field's seam: what decodes a sample's chart point.
//!
//! The march above the dispatch asks a [`Decode`] for a sample's IC and knows no chart. [`Held`] is the chart a sim key
//! names ([`crate::contract::sim_config::ChartId`]) at f32, the precision the GPU's uniform reads; every
//! [`SliceChart`] decodes by the CPU's f64 evaluation of the widened parameters (`decode_only_with`), so the latent
//! chart's decode is the same call it was before the seam.
//!
//! **One window.** The sim key's window is the one window on the chart's own coordinates. The third-body chart is built
//! with its own window the identity (centre and half `½`: `ξ = u`, `η = v` exactly in f64), so the key's window alone
//! places a sample on the `(ξ, η)` plane. Don't give the chart a window of its own as well: the two would compose.

use kernel::chart::{Latent, ThirdBody};
use kernel::generated::links::Defaults;
use kernel::stage::decode::DecodeOut;

use super::FieldError;
use crate::contract::sim_config::{ChartId, SimConfig};
use crate::decode_dispatch::decode_only_with;
use crate::first_slice::SliceChart;

/// What decodes a chart point `uv` to the IC the field marches, at f64.
pub trait Decode: Send + Sync {
    /// The decode at `uv` under `key` (only its kernel variant is read).
    fn decode(&self, uv: [f64; 2], key: &SimConfig) -> Result<DecodeOut<f64>, FieldError>;
}

impl<C: SliceChart + Send + Sync> Decode for C {
    fn decode(&self, uv: [f64; 2], key: &SimConfig) -> Result<DecodeOut<f64>, FieldError> {
        decode_only_with::<C, Defaults>(self, uv, key, None).map_err(|e| FieldError::Decode(e.0))
    }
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

/// The chart a sim key names, at f32.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Held {
    /// The latent chart of the key's plane.
    Latent(Latent<f32>),
    /// The third-body plane at rest.
    ThirdBody(ThirdBody<f32>),
}

impl Held {
    /// The chart `sim` names; an error for a third-body key whose masses are not positive, finite and summing to 1
    /// (one spelling per sim: [`ChartId::third_body`] normalises).
    pub fn of(sim: &SimConfig) -> Result<Self, FieldError> {
        match sim.chart.id {
            ChartId::Latent => Ok(Held::Latent(super::latent(sim))),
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
                Ok(Held::ThirdBody(third_body(masses)))
            }
        }
    }

    /// The latent chart, where the key names it.
    pub fn latent(&self) -> Option<&Latent<f32>> {
        match self {
            Held::Latent(c) => Some(c),
            Held::ThirdBody(_) => None,
        }
    }
}

impl Decode for Held {
    fn decode(&self, uv: [f64; 2], key: &SimConfig) -> Result<DecodeOut<f64>, FieldError> {
        match self {
            Held::Latent(c) => c.decode(uv, key),
            Held::ThirdBody(c) => c.decode(uv, key),
        }
    }
}
