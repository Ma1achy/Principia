//! What a quad job delivers and how a backend is run for it: the [`Body`] a job's samples come as, the [`JobError`] it
//! fails with, and [`job_body`], which marches one quad through a [`FieldBackend`] under a guard. The sources that run
//! jobs, on worker threads or on the calling thread, are `quadtree::march`; the planner decides which jobs are wanted.
//!
//! **Errors are values**: a refusal ([`JobError::Refused`]) or a backend that panics, as a lost device does
//! ([`JobError::Lost`]), is a job's failure, never the worker's death.

use std::fmt;
use std::panic::{catch_unwind, AssertUnwindSafe};

use crate::contract::sim_config::SimConfig;
use crate::field::{Cancel, Field, FieldBackend, FieldError, Stored};

/// What a job delivers.
#[derive(Clone, Debug)]
pub enum Body {
    /// The field with each sample's stored record.
    Stored(Stored),
    /// The field's outcomes alone, from a backend that keeps no records; `why` is its refusal.
    Outcomes {
        /// The field.
        field: Field,
        /// Why the backend gave no records.
        why: FieldError,
    },
}

impl Body {
    /// The samples' field, whichever the backend kept.
    pub fn field(&self) -> &Field {
        match self {
            Body::Stored(s) => &s.field,
            Body::Outcomes { field, .. } => field,
        }
    }
}

/// Why a job produced no field.
#[derive(Clone, Debug, PartialEq)]
pub enum JobError {
    /// The backend refused the key: a horizon dispatch rejects, a field it cannot hold. The typed error, which shows as
    /// its own labels and values.
    Refused(FieldError),
    /// The backend panicked, as a lost device does; the message it gave.
    Lost(String),
}

impl fmt::Display for JobError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(why) => why.fmt(f),
            Self::Lost(why) => write!(f, "backend lost · {why}"),
        }
    }
}

impl std::error::Error for JobError {}

/// `backend` called under a guard, so a panic in it is a [`JobError::Lost`] and not the worker's death. Don't call
/// the backend outside this: a dead worker leaves every later request waiting for a job that never runs.
pub(crate) fn guarded<T>(call: impl FnOnce() -> T) -> Result<T, JobError> {
    catch_unwind(AssertUnwindSafe(call)).map_err(|payload| {
        let why = payload
            .downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "the backend panicked".to_owned());
        JobError::Lost(why)
    })
}

/// Copy `copy` of the quad of `sim` at `size` through `backend`, its records at `landing` (`None`: the horizon's): its
/// body, `None` where `cancel` stopped it. Only copy 0 at the horizon falls back to the outcomes alone: `field` is the
/// centres' at the horizon, so for any other copy or landing it would be another picture delivered as this one.
pub(crate) fn job_body(
    backend: &dyn FieldBackend,
    sim: &SimConfig,
    size: [usize; 2],
    copy: u32,
    landing: Option<u32>,
    cancel: &Cancel,
) -> Result<Option<Body>, JobError> {
    match guarded(|| backend.stored_at(sim, size, copy, landing, cancel))? {
        Ok(Some(stored)) => Ok(Some(Body::Stored(stored))),
        Ok(None) => Ok(None),
        Err(why) if copy != 0 || landing.is_some() => Err(JobError::Refused(why)),
        Err(why) => match guarded(|| backend.field(sim, size))? {
            Ok(field) => Ok(Some(Body::Outcomes { field, why })),
            Err(e) => Err(JobError::Refused(e)),
        },
    }
}
