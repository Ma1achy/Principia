//! The sync grid: the regularised occupants' fixed quantum of physical time (integrator_contract Part 2a § "The sync
//! grid is a fixed quantum of physical time").
//!
//! **One grid.** The boundaries are `t = k·Δ_sync`, `Δ_sync` the register's `delta_sync` ([`delta_sync`]), the same for
//! every run, independent of the horizon `T` and of frame timing; never `t_max / n_sync`. A boundary's time is one
//! product, `k·Δ_sync` ([`boundary_time`]), never a running sum.
//!
//! **`ADVANCE` stops only on the grid.** A seam call's `t_now` and `t_target` are macro-step indices, physical time
//! `index·dt_macro`; each is mapped to the latest boundary at or before it ([`boundary_of_step`],
//! [`boundary_at_or_before`]), and the march runs from the one to the other. An off-grid target returns the boundary
//! before it, so live march, catch-up and a re-boot from `t = 0` reach the same boundary state bitwise, whatever the
//! targets asked for and whatever `dt_macro` the horizon gives. A terminal still latches at the step it fires on,
//! between boundaries or not (Part 7).
//!
//! **`Δ_sync` is when the march is looked at; `η` and `Δ_ref` size its steps.** Each march's interval is
//! `dt_left = Δ_sync`, which the landing clamp and the landing read. Heggie's and logH's step limit and entry size read
//! the fixed reference quantum `Δ_ref` ([`delta_ref`]) in its place, `η·Δ_ref/d`, so a finer `Δ_sync` adds landings
//! without shrinking the steps between them. Aarseth–Zare's read `Δ_sync`: it re-registers at every boundary, so its
//! accuracy follows `Δ_sync` whatever its step rule (pitfalls §4). `Δ_sync` and `η` reach each configuration at run
//! time (`HgConfig::params`, `LhConfig::params`, `AzConfig::params`).
//!
//! The unregularised occupants' macro-step grid, `dt_macro = max(10⁻³, T/65535)`, is not this grid.

use super::az::AzReal;
use crate::driver::advance::Width;
use crate::generated::constants::DELTA_SYNC;

/// The register's `Δ_sync` at the width `R`: 1/8, exact at both widths.
#[inline]
pub fn delta_sync<R: Width>() -> R {
    R::at_width(const { DELTA_SYNC as f32 }, DELTA_SYNC)
}

/// The reference quantum `Δ_ref` at the width `R`: 1/8, exact at both widths. Heggie's and logH's steps are sized from
/// it, not from `Δ_sync`. Don't tie it to `Δ_sync`: it is 1/8 at every `Δ_sync`, so that `Δ_sync` changes only where
/// the march lands; equal to the default `Δ_sync`, so the defaults march bitwise as when steps were sized from it.
#[inline]
pub fn delta_ref<R: Width>() -> R {
    R::at_width(0.125, 0.125)
}

/// The default step factor `η` at the width `R`: 0.01, the field's.
#[inline]
pub fn eta<R: Width>() -> R {
    R::at_width(0.01, 0.01)
}

/// The physical time of boundary `k`, `k·Δ_sync`: one product, so boundary `k` is the same time however it was reached.
#[inline]
pub fn boundary_time<R: AzReal>(k: u32, delta_sync: R) -> R {
    R::count(k) * delta_sync
}

/// The latest sync boundary at or before the physical time `t`: `k` with `k·Δ_sync ≤ t < (k + 1)·Δ_sync`, decided by
/// those products, comparison-only (Part 2c rule 2); `0` for a `t` before the first boundary after `0`.
#[inline]
pub fn boundary_at_or_before<R: AzReal>(t: R, delta_sync: R) -> u32 {
    let mut k = (t / delta_sync).whole();
    if k > 0 && R::count(k) * delta_sync > t {
        k -= 1;
    }
    if k < u32::MAX && R::count(k + 1) * delta_sync <= t {
        k += 1;
    }
    k
}

/// The boundary a seam call's macro-step index `index` maps to: the latest at or before its physical time
/// `index·dt_macro` ([`boundary_at_or_before`]).
#[inline]
pub fn boundary_of_step<R: AzReal>(index: u32, dt_macro: R, delta_sync: R) -> u32 {
    boundary_at_or_before(R::count(index) * dt_macro, delta_sync)
}
