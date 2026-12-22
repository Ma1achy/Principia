//! Dispatch's refusals (integrator_contract Part 5, "Exact step-index timing invariant"; dd_simstate_payload §2,
//! `times`, and §8; R-86, R-502, R-610, R-668): what a [`SimUniforms`] must satisfy before anything is dispatched under
//! it, each refusal a typed [`DispatchError`] with its reason. [`validate`] checks, in order:
//!
//! - **The horizon's range**, `T_horizon ∈ [0.4, 200]` (R-610): `T` finite; at least one escape window, the carried
//!   `escape_window` (0.4, provisional, R-29), since below it the escape arm cannot fire, the floor following the
//!   window's value; at most the cap, 200, until long horizons are measured for cost. Dispatch refuses a `T` outside
//!   the range and never clamps it: a sim key is dispatched as given or not at all. A window that is not finite and
//!   positive is refused first, since the floor is read from it.
//! - **The horizon's steps**, `horizon_steps = ⌈T/dt_macro⌉ ≤ 65535`, evaluated in f64 ([`horizon_steps`]), with
//!   `dt_macro` finite and positive: the exact u16 `t_end_step` and `t_dmin_step` hold every step index only then, and
//!   there is no fallback format; a longer integration takes a coarser `dt_macro` or march epochs (R-86). `dt_macro`
//!   must stay finite rounded to f32 as well, since [`Validated::wrapper_uniforms_f32`] hands that value to the
//!   kernel, and its smallest substep, `dt_macro / N_max` at f32, must be a normal f32: infinity or 0 would make every
//!   substep's `dt` not a time step, and a backend that flushes subnormal results (Metal; determinism note rule 6,
//!   R-547; integrator contract Part 5, branch-cut crossing detection) reads a subnormal substep as 0 where the CPU
//!   keeps it.
//! - **The `N_sub` table** (R-502): the host generator's refusal of the carried `r_sub`, `gamma_sub` and `N_max`
//!   (`kernel::driver::nsub_table`), an `N_max` above the table's maximum length among them, is returned as it is;
//!   and the carried table must be the generator's for them, bit for bit, never another config's.
//! - **The joint bound** `horizon_steps × N_max ≤ 2³² − 1`, so the exact `total_substeps` u32 cannot overflow
//!   ([`check_total_substeps`]). With `horizon_steps ≤ 65535` and `N_max` at most the table's maximum length it holds
//!   for every accepted sim key; it is asserted all the same, as Part 5 asks.
//! - **The carried lengths and thresholds**, each refused with its own reason where the branch it feeds would silently
//!   read as "never" or not a number: `r_coll` and `r_close` finite and not negative (`r_coll = 0` is accepted, Part
//!   7's "refuses to regularise"); `r_coll²` rounded once to f32, the kernel's collision threshold
//!   (`kernel::detect::collision::CollisionRadius::from_r_coll`), finite: a `±∞` may be tested only on its bits
//!   (gpu_determinism_note § "The discipline", rule 4), and a finite-math backend may not honour `d² < +∞`, so an
//!   `r_coll` above about `1.8·10¹⁹` is refused, never clamped to `f32::MAX`: dispatch refuses a carried value rather
//!   than alter it, as it does `T`, and as the `N_sub` table refuses an infinite threshold (R-502); `tau` finite and
//!   positive, since Part 7's escape test `|Δn̂| < tau` is strict and `|Δn̂|` is never below 0, so at `tau = 0` escape
//!   never fires; `eps_E` and `eps_L` finite and positive, since each is only the floor under a relative drift's
//!   denominator, `δE = ΔE / max(ε_E, |E₀|)` (dd_integrator §3.5), and with a floor not positive and `E₀ = 0`, on the
//!   `E` axis of an `(L_z, E)` chart, the drift is `0/0`.
//! - **The softening length**, `epsilon = 0`: no force law takes `epsilon`, and the corpus does not define softened
//!   gravity (dd_generation_root §3.7, "Open"; RQ-627), so a run with any other `epsilon`, NaN and ±∞ included, would
//!   come back Newtonian under the `softened` tag. It is refused until the force law is built.
//! - **The units**, `g = 1` and then `m_total = 1`: the kernel runs only at `G = 1` and `M = 1` (Part 5; R-668), so a
//!   run with any other value, NaN and ±∞ included, would be a `G = 1`, `M = 1` run keyed under the value carried. A
//!   source in another `G` or total mass is converted at the import boundary (`validation::import`), never carried
//!   here.
//! - **The landing grid**, `delta_sync` (docs/design/principia_one_march.md, "One clock"): finite, at least the
//!   register's floor `delta_sync_min`, above the stored tick at every horizon so each interval keeps ticks of its own,
//!   and at most the register's escape window, 0.4, so a window at its default holds a landing. The ceiling is the
//!   register's, not the carried window: a key that narrows its window keeps the default grid.
//!   The 16-bit tick adds no refusal, and `T`'s own range is unchanged. Under `none`, `Δ_sync` must also be whole
//!   `dt_step` blocks ([`check_none_interval`]), which the caller that knows the pair checks.
//!
//! A sim key that passes is a [`Validated`], the one way to the kernel's `WrapperUniforms`; [`dispatch`] launches only
//! a validated one, so a refused sim key dispatches nothing.

use core::fmt;

use kernel::detect::collision::CollisionRadius;
use kernel::driver::march::WrapperUniforms;
use kernel::driver::nsub_table::{thresholds, NsubTableError};
use ledger::constants::{
    DELTA_SYNC_MIN, DISPATCH_CHUNK_SUBSTEPS, DT_MACRO_FLOOR, ESCAPE_WINDOW, G, HORIZON_STEPS_MAX,
    M_TOTAL, T_HORIZON_MAX,
};

use crate::contract::sim_uniforms::{horizon_steps, SimUniforms};

/// Why dispatch refused a sim key (the module's note).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DispatchError {
    /// The escape window is not finite and positive, so the horizon has no floor.
    EscapeWindow {
        /// The window carried.
        escape_window: f64,
    },
    /// `T_horizon` is not finite.
    HorizonNotFinite {
        /// The `T` carried.
        t_horizon: f64,
    },
    /// `T_horizon` is below one escape window, where the escape arm cannot fire (R-610).
    HorizonBelowWindow {
        /// The `T` carried.
        t_horizon: f64,
        /// The escape window, the floor.
        escape_window: f64,
    },
    /// `T_horizon` is above the cap, 200 (R-610).
    HorizonAboveCap {
        /// The `T` carried.
        t_horizon: f64,
    },
    /// `dt_macro` is not finite and positive at f64, or not finite at f32, or its smallest substep, `dt_macro / N_max`
    /// at f32, is not a normal f32.
    DtMacro {
        /// The `dt_macro` carried.
        dt_macro: f64,
    },
    /// `⌈T/dt_macro⌉` is above 65535, which the exact u16 step indices cannot hold (R-86).
    HorizonSteps {
        /// The `T` carried.
        t_horizon: f64,
        /// The `dt_macro` carried.
        dt_macro: f64,
        /// `⌈T/dt_macro⌉` in f64.
        steps: f64,
    },
    /// The host generator refused the substep law (R-502).
    Nsub(NsubTableError),
    /// `r_coll` is not finite or is negative: at NaN `d² < r_coll²` is never true, so collisions would be silently off.
    CollisionRadius {
        /// The `r_coll` carried.
        r_coll: f64,
    },
    /// `r_coll²` rounded once to f32, the kernel's collision threshold, is not finite: the collision branch would
    /// compare with `+∞` (gpu_determinism_note rule 4).
    CollisionThreshold {
        /// The `r_coll` carried.
        r_coll: f64,
    },
    /// `tau` is not finite and positive: `|Δn̂| < tau` would never be true, so escape would be silently off.
    EscapeThreshold {
        /// The `tau` carried.
        tau: f64,
    },
    /// `r_close` is not finite or is negative, so the close-encounter count would never count.
    CloseDistance {
        /// The `r_close` carried.
        r_close: f64,
    },
    /// `eps_E` is not finite and positive: at `E₀ = 0` the relative energy drift would be `0/0` or `x/0`.
    EnergyDriftFloor {
        /// The `eps_E` carried.
        eps_e: f64,
    },
    /// `eps_L` is not finite and positive: at `L₀ = 0` the relative angular momentum drift would be `0/0` or `x/0`.
    AngularMomentumDriftFloor {
        /// The `eps_L` carried.
        eps_l: f64,
    },
    /// `epsilon` is not 0: softened gravity is not built (RQ-627).
    Softening {
        /// The `epsilon` carried.
        epsilon: f64,
    },
    /// `g` is not 1: the kernel runs only at `G = 1` (R-668).
    GravitationalConstant {
        /// The `g` carried.
        g: f64,
    },
    /// `m_total` is not 1: the kernel runs only at `M = 1` (R-668).
    TotalMass {
        /// The `m_total` carried.
        m_total: f64,
    },
    /// `delta_sync` is not finite, is below the floor `delta_sync_min`, or is above the register's escape window.
    SyncQuantum {
        /// The `delta_sync` carried.
        delta_sync: f64,
    },
    /// The carried threshold table is not the host generator's for the carried `r_sub`, `gamma_sub` and `N_max`.
    StaleThresholds,
    /// `horizon_steps × N_max` is above `2³² − 1`, which the exact `total_substeps` u32 cannot hold.
    TotalSubsteps {
        /// `⌈T/dt_macro⌉`.
        horizon_steps: u32,
        /// The `N_max` carried.
        n_max: u32,
    },
    /// Under `none`, `Δ_sync` is not a whole number of `dt_step` blocks.
    NoneBlocks {
        /// `Δ_sync`.
        delta_sync: f64,
        /// `dt_step`.
        dt_step: f64,
    },
    /// Under `none`, an interval's most steps, `M × N_max`, are above the interval step cap, so it could be landed
    /// early.
    NoneInterval {
        /// `M = Δ_sync/dt_step`.
        blocks: u32,
        /// The `N_max` carried.
        n_max: u32,
    },
}

impl fmt::Display for DispatchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::EscapeWindow { escape_window } => write!(
                f,
                "the escape window {escape_window} is not finite and positive, so the horizon has no floor"
            ),
            Self::HorizonNotFinite { t_horizon } => {
                write!(f, "T_horizon {t_horizon} is not finite")
            }
            Self::HorizonBelowWindow {
                t_horizon,
                escape_window,
            } => write!(
                f,
                "T_horizon {t_horizon} is refused: below one closure window ({escape_window}) the escape arm cannot \
                 fire (R-610)"
            ),
            Self::HorizonAboveCap { t_horizon } => write!(
                f,
                "T_horizon {t_horizon} is refused: above the cap, {}, until long horizons are measured for cost \
                 (R-610)",
                T_HORIZON_MAX.number()
            ),
            Self::DtMacro { dt_macro } => {
                write!(
                    f,
                    "dt_macro {dt_macro} is not finite and positive at f64, or not finite at f32, or its smallest \
                     substep, dt_macro / N_max at f32, is not a normal f32"
                )
            }
            Self::HorizonSteps {
                t_horizon,
                dt_macro,
                steps,
            } => write!(
                f,
                "⌈T/dt_macro⌉ = ⌈{t_horizon}/{dt_macro}⌉ = {steps} macro-steps is above {}, which the exact u16 step \
                 indices cannot hold (R-86): use a coarser dt_macro or march epochs",
                HORIZON_STEPS_MAX.number()
            ),
            Self::Nsub(e) => write!(f, "{e}"),
            Self::CollisionRadius { r_coll } => write!(
                f,
                "r_coll {r_coll} is refused: not finite or negative, the collision branch would never fire"
            ),
            Self::CollisionThreshold { r_coll } => write!(
                f,
                "r_coll {r_coll} is refused: its square rounded to f32, the collision threshold, is not finite"
            ),
            Self::EscapeThreshold { tau } => write!(
                f,
                "tau {tau} is refused: not finite and positive, the escape arm would never fire"
            ),
            Self::CloseDistance { r_close } => write!(
                f,
                "r_close {r_close} is refused: not finite or negative, no close encounter would be counted"
            ),
            Self::EnergyDriftFloor { eps_e } => write!(
                f,
                "eps_E {eps_e} is refused: the relative energy drift's floor is not finite and positive"
            ),
            Self::AngularMomentumDriftFloor { eps_l } => write!(
                f,
                "eps_L {eps_l} is refused: the relative angular momentum drift's floor is not finite and positive"
            ),
            Self::Softening { epsilon } => write!(
                f,
                "epsilon {epsilon} is refused: softened gravity is not built, no force law takes epsilon \
                 (RQ-627); only epsilon = 0 is dispatched"
            ),
            Self::GravitationalConstant { g } => write!(
                f,
                "g {g} is refused: the kernel runs only at G = 1; a source in another G is converted at the import \
                 boundary (R-668)"
            ),
            Self::TotalMass { m_total } => write!(
                f,
                "m_total {m_total} is refused: the kernel runs only at M = 1; a source in another total mass is \
                 converted at the import boundary (R-668)"
            ),
            Self::SyncQuantum { delta_sync } => write!(
                f,
                "delta_sync {delta_sync} is refused: Δ_sync must be in [{DELTA_SYNC_FLOOR}, {DELTA_SYNC_CEILING}], from \
                 the floor that keeps each landing its own tick to one escape window"
            ),
            Self::StaleThresholds => write!(
                f,
                "the N_sub threshold table is not the host generator's for this r_sub, gamma_sub and N_max (R-502)"
            ),
            Self::TotalSubsteps {
                horizon_steps,
                n_max,
            } => write!(
                f,
                "horizon_steps × N_max = {horizon_steps} × {n_max} is above 2^32 − 1, which the exact \
                 total_substeps u32 cannot hold"
            ),
            Self::NoneBlocks {
                delta_sync,
                dt_step,
            } => write!(
                f,
                "delta_sync {delta_sync} is refused under none: it is not a whole number of dt_step {dt_step} blocks"
            ),
            Self::NoneInterval { blocks, n_max } => write!(
                f,
                "N_max {n_max} is refused under none: an interval's {blocks} × {n_max} steps are above the interval \
                 step cap, {}",
                DISPATCH_CHUNK_SUBSTEPS.number()
            ),
        }
    }
}

impl From<NsubTableError> for DispatchError {
    fn from(e: NsubTableError) -> Self {
        Self::Nsub(e)
    }
}

/// A sim key dispatch accepted ([`validate`]), with its `horizon_steps`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Validated {
    uniforms: SimUniforms,
    horizon_steps: u32,
}

impl Validated {
    /// The sim key accepted.
    pub fn uniforms(&self) -> &SimUniforms {
        &self.uniforms
    }

    /// `horizon_steps = ⌈T/dt_macro⌉`, at most 65535: the macro-steps to the horizon, and the denominator of the
    /// `times` display fractions.
    pub fn horizon_steps(&self) -> u32 {
        self.horizon_steps
    }

    /// The kernel loop's values at f64: `dt_macro`, `horizon_steps`, `N_max` and the table.
    pub fn wrapper_uniforms_f64(&self) -> WrapperUniforms<f64> {
        WrapperUniforms {
            dt_macro: self.uniforms.dt_macro,
            horizon_steps: self.horizon_steps,
            n_max: self.uniforms.n_max,
            thresholds: self.uniforms.thresholds,
        }
    }

    /// The kernel loop's values at f32: `dt_macro` rounded once to f32, the rest as at f64.
    pub fn wrapper_uniforms_f32(&self) -> WrapperUniforms<f32> {
        WrapperUniforms {
            dt_macro: self.uniforms.dt_macro as f32,
            horizon_steps: self.horizon_steps,
            n_max: self.uniforms.n_max,
            thresholds: self.uniforms.thresholds,
        }
    }

    /// The accepted `Δ_sync`, rounded once to f32, the landing grid the kernel marches and the read side reads on.
    pub fn delta_sync_f32(&self) -> f32 {
        self.uniforms.delta_sync as f32
    }

    /// The accepted `stop_on_escape`: whether the first escape label stops the march (`kernel::driver::cadence`'s
    /// note), the wrapper cadence's mode.
    pub fn stop_on_escape(&self) -> bool {
        self.uniforms.stop_on_escape
    }

    /// The kernel's collision threshold for the accepted `r_coll` (integrator_contract Part 7): `r_coll²` rounded once
    /// to f32 (`kernel::detect::collision::CollisionRadius::from_r_coll`), the same at f64 and f32, so the collision
    /// branch reads the sim key's value on every pipeline. `r_coll` itself stays on the sim key
    /// ([`SimUniforms::sim_key_bytes`]), which every output is keyed by.
    pub fn collision_radius(&self) -> CollisionRadius {
        CollisionRadius::from_r_coll(self.uniforms.r_coll)
    }
}

/// `none`'s interval (docs/design/principia_one_march.md, "The regulariser, the outer box"): `Δ_sync` a whole number
/// `M` of `dt_step` blocks, to within `10⁻⁹` of a block, and `M × N_max` at most the interval step cap, so `none` never
/// lands an interval early. Returns `M`.
pub fn check_none_interval(
    delta_sync: f64,
    dt_step: f64,
    n_max: u32,
) -> Result<u32, DispatchError> {
    let ratio = delta_sync / dt_step;
    let blocks = ratio.round();
    if !(ratio.is_finite() && blocks >= 1.0 && (ratio - blocks).abs() <= 1e-9 * blocks) {
        return Err(DispatchError::NoneBlocks {
            delta_sync,
            dt_step,
        });
    }
    let blocks = blocks as u32;
    if u64::from(blocks) * u64::from(n_max) > DISPATCH_CHUNK_SUBSTEPS.number() as u64 {
        return Err(DispatchError::NoneInterval { blocks, n_max });
    }
    Ok(blocks)
}

/// The joint bound `horizon_steps × N_max ≤ 2³² − 1` (Part 5; payload §8), in exact integer arithmetic.
pub fn check_total_substeps(horizon_steps: u32, n_max: u32) -> Result<(), DispatchError> {
    if u64::from(horizon_steps) * u64::from(n_max) > u64::from(u32::MAX) {
        return Err(DispatchError::TotalSubsteps {
            horizon_steps,
            n_max,
        });
    }
    Ok(())
}

/// The horizon's range (R-610): `t` finite, at least `escape_window`, at most the cap.
fn check_horizon(t: f64, escape_window: f64) -> Result<(), DispatchError> {
    if !(escape_window.is_finite() && escape_window > 0.0) {
        return Err(DispatchError::EscapeWindow { escape_window });
    }
    if !t.is_finite() {
        return Err(DispatchError::HorizonNotFinite { t_horizon: t });
    }
    if t < escape_window {
        return Err(DispatchError::HorizonBelowWindow {
            t_horizon: t,
            escape_window,
        });
    }
    if t > T_HORIZON_MAX.number() {
        return Err(DispatchError::HorizonAboveCap { t_horizon: t });
    }
    Ok(())
}

/// A length that must be finite and not negative.
fn finite_not_negative(x: f64) -> bool {
    x.is_finite() && x >= 0.0
}

/// A threshold or floor that must be finite and positive; `-0.0 > 0.0` is false, so ±0 are both refused.
fn finite_positive(x: f64) -> bool {
    x.is_finite() && x > 0.0
}

/// The carried lengths and thresholds, the softening length, the units and the landing grid (the module's note).
fn check_carried(u: &SimUniforms) -> Result<(), DispatchError> {
    check_r_coll(u.r_coll)?;
    if !finite_positive(u.tau) {
        return Err(DispatchError::EscapeThreshold { tau: u.tau });
    }
    if !finite_not_negative(u.r_close) {
        return Err(DispatchError::CloseDistance { r_close: u.r_close });
    }
    if !finite_positive(u.eps_e) {
        return Err(DispatchError::EnergyDriftFloor { eps_e: u.eps_e });
    }
    if !finite_positive(u.eps_l) {
        return Err(DispatchError::AngularMomentumDriftFloor { eps_l: u.eps_l });
    }
    // NaN != 0, so NaN is refused here too.
    if u.epsilon != 0.0 {
        return Err(DispatchError::Softening { epsilon: u.epsilon });
    }
    // NaN != 1, so NaN is refused here too.
    if u.g != G.number() {
        return Err(DispatchError::GravitationalConstant { g: u.g });
    }
    if u.m_total != M_TOTAL.number() {
        return Err(DispatchError::TotalMass { m_total: u.m_total });
    }
    check_delta_sync(u.delta_sync)
}

/// `Δ_sync`'s floor, the register's `delta_sync_min`.
pub const DELTA_SYNC_FLOOR: f64 = DELTA_SYNC_MIN.number();

/// `Δ_sync`'s ceiling, the register's `escape_window`.
pub const DELTA_SYNC_CEILING: f64 = ESCAPE_WINDOW.number();

/// The landing grid's range (the module's note): `delta_sync` in `[delta_sync_min, escape_window]`.
pub fn check_delta_sync(delta_sync: f64) -> Result<(), DispatchError> {
    // NaN is in no range, so it is refused here too.
    if !(DELTA_SYNC_FLOOR..=DELTA_SYNC_CEILING).contains(&delta_sync) {
        return Err(DispatchError::SyncQuantum { delta_sync });
    }
    Ok(())
}

/// Whether the march can run on the collision radius `r_coll` (the module's note): finite, not negative, its square
/// finite once rounded to f32.
pub fn check_r_coll(r_coll: f64) -> Result<(), DispatchError> {
    if !finite_not_negative(r_coll) {
        return Err(DispatchError::CollisionRadius { r_coll });
    }
    if !((r_coll * r_coll) as f32).is_finite() {
        return Err(DispatchError::CollisionThreshold { r_coll });
    }
    Ok(())
}

/// [`check_none_interval`] at the register's `dt_step`: whether `none` can march on `delta_sync` with `n_max`.
pub fn check_none_grid(delta_sync: f64, n_max: u32) -> Result<u32, DispatchError> {
    check_none_interval(delta_sync, DT_MACRO_FLOOR.number(), n_max)
}

/// `uniforms` checked against every refusal of the module's note, in its order: the accepted sim key with its
/// `horizon_steps`, or the first refusal.
pub fn validate(uniforms: &SimUniforms) -> Result<Validated, DispatchError> {
    let (t, dt) = (uniforms.t_horizon, uniforms.dt_macro);
    check_horizon(t, uniforms.escape_window)?;
    if !(dt.is_finite() && dt > 0.0) {
        return Err(DispatchError::DtMacro { dt_macro: dt });
    }
    let steps = horizon_steps(t, dt);
    if steps > HORIZON_STEPS_MAX.number() {
        return Err(DispatchError::HorizonSteps {
            t_horizon: t,
            dt_macro: dt,
            steps,
        });
    }
    let dt_f32 = dt as f32;
    if !(dt_f32.is_finite() && dt_f32 / uniforms.n_max as f32 >= f32::MIN_POSITIVE) {
        return Err(DispatchError::DtMacro { dt_macro: dt });
    }
    if thresholds(&uniforms.substep_law())? != uniforms.thresholds {
        return Err(DispatchError::StaleThresholds);
    }
    // `steps` is a whole number in [1, 65535] here: `t` and `dt` are finite and positive, and their quotient's
    // ceiling is at most 65535.
    let horizon_steps = steps as u32;
    check_total_substeps(horizon_steps, uniforms.n_max)?;
    check_carried(uniforms)?;
    Ok(Validated {
        uniforms: *uniforms,
        horizon_steps,
    })
}

/// Validates `uniforms` and, only if dispatch accepts it, calls `launch` with the validated sim key, once; a refused
/// sim key returns its refusal and launches nothing.
pub fn dispatch<T>(
    uniforms: &SimUniforms,
    launch: impl FnOnce(&Validated) -> T,
) -> Result<T, DispatchError> {
    let validated = validate(uniforms)?;
    Ok(launch(&validated))
}
