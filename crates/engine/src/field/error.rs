//! Why a field run failed or was refused, as a value a front end can match and show: [`FieldError`].
//!
//! The message each variant displays is labels and values only, short enough to sit where the picture would be. Don't
//! put an explanation in one: the variant says what happened, and a caller that wants more has the value.

use std::fmt;

use kernel::payload::ReadParams;
use ledger::constants::HORIZON_STEPS_MAX;

use crate::compute::ComputeError;
use crate::contract::sim_config::SimConfig;
use crate::dispatch::validate::DispatchError;
use crate::field::occupant::OccupantRefused;

/// Why a field was not computed.
#[derive(Clone, Debug, PartialEq)]
pub enum FieldError {
    /// Dispatch refused the sim key: a horizon outside its range, or a loop whose total substeps no u32 holds.
    Dispatch(DispatchError),
    /// The march targets more sync boundaries than the stored step count holds ([`check_steps`]).
    HorizonTooLong {
        /// The horizon `T`.
        t_horizon: f64,
        /// The sync boundaries it targets.
        steps: u32,
        /// The most a stored step count holds.
        limit: u32,
    },
    /// The backend does not march the sim key's occupant pair: shown as the pair and why, like a refused horizon.
    Occupant(OccupantRefused),
    /// The compute pipeline was not built or not bound.
    Pipeline(String),
    /// The CPU worker pool did not start, or was configured twice.
    Pool(String),
    /// A sample's decode failed.
    Decode(String),
    /// A device readback failed.
    Readback(String),
    /// A buffer, grid or record count does not fit what it feeds.
    Shape(String),
    /// The backend keeps no stored records: the one error a front end answers by drawing the outcomes alone.
    NoRecords,
    /// The backend marches each sample at its centre alone: a supersampling copy past copy 0 is refused.
    NoCopies,
    /// The backend marches only to the horizon: a quad at an earlier landing is refused.
    NoLandings,
}

impl FieldError {
    /// Whether the backend gave no records, which is not a failure of the run: its outcomes are still there to ask for.
    pub fn is_no_records(&self) -> bool {
        matches!(self, Self::NoRecords)
    }
}

impl fmt::Display for FieldError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Dispatch(e) => match *e {
                DispatchError::HorizonAboveCap { t_horizon } => write!(
                    f,
                    "horizon {t_horizon} · cap {}",
                    ledger::constants::T_HORIZON_MAX.number()
                ),
                DispatchError::HorizonBelowWindow {
                    t_horizon,
                    escape_window,
                } => write!(f, "horizon {t_horizon} · floor {escape_window}"),
                DispatchError::HorizonNotFinite { t_horizon } => {
                    write!(f, "horizon {t_horizon} · not finite")
                }
                DispatchError::HorizonSteps {
                    t_horizon, steps, ..
                } => write!(
                    f,
                    "horizon {t_horizon} · {steps} steps · limit {}",
                    HORIZON_STEPS_MAX.number()
                ),
                DispatchError::TotalSubsteps {
                    horizon_steps,
                    n_max,
                } => write!(
                    f,
                    "steps {horizon_steps} × N_max {n_max} · limit {}",
                    u32::MAX
                ),
                other => write!(f, "dispatch refused · {other:?}"),
            },
            Self::HorizonTooLong {
                t_horizon,
                steps,
                limit,
            } => write!(f, "horizon {t_horizon} · {steps} steps · limit {limit}"),
            Self::Occupant(e) => e.fmt(f),
            Self::Pipeline(m) => write!(f, "pipeline · {m}"),
            Self::Pool(m) => write!(f, "worker pool · {m}"),
            Self::Decode(m) => write!(f, "decode · {m}"),
            Self::Readback(m) => write!(f, "readback · {m}"),
            Self::Shape(m) => write!(f, "shape · {m}"),
            Self::NoRecords => f.write_str("records · none kept"),
            Self::NoCopies => f.write_str("copies · centre only"),
            Self::NoLandings => f.write_str("landings · horizon only"),
        }
    }
}

impl std::error::Error for FieldError {}

impl From<DispatchError> for FieldError {
    fn from(e: DispatchError) -> Self {
        Self::Dispatch(e)
    }
}

/// The GPU side's string error, for the survey buffers' constructor, which reports every failure as one.
impl From<FieldError> for ComputeError {
    fn from(e: FieldError) -> Self {
        ComputeError(e.to_string())
    }
}

/// The one place the stored step count's limit is checked: an error where the march targets more sync boundaries than
/// `HORIZON_STEPS_MAX`, the 16 bits of `t_end_step`. The limit is [`HORIZON_STEPS_MAX`] and not a literal: don't
/// repeat 65535 at a call site.
pub fn check_steps(sim: &SimConfig, read: &ReadParams) -> Result<(), FieldError> {
    check_horizon_steps(sim.horizon.t, read.horizon_steps)
}

/// [`check_steps`] on the horizon and its sync boundaries themselves.
pub fn check_horizon_steps(t_horizon: f64, steps: u32) -> Result<(), FieldError> {
    let limit = HORIZON_STEPS_MAX.number() as u32;
    if steps > limit {
        return Err(FieldError::HorizonTooLong {
            t_horizon,
            steps,
            limit,
        });
    }
    Ok(())
}
