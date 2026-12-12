//! Event times in ticks (docs/design/principia_one_march.md, "Event times keep 0.001 resolution").
//!
//! The stored `t_end_step`, `t_dmin_step` and `closure_step` are u16 ticks `τ`: `dt_step`, or `T/65535` past
//! `T = 65535·dt_step`, the stretch for storage only. Landing `k` is at tick `⌈kΔ_sync/τ⌉`; anything inside interval `k`
//! at `⌈kΔ_sync/τ⌉ + ⌊t_local/τ⌋`, clamped into `[⌈kΔ_sync/τ⌉, ⌈(k+1)Δ_sync/τ⌉ − 1]`. So the read side's
//! `n_land = ⌊t·τ/Δ_sync⌋` ([`crate::payload::landings`]) is exactly the landings completed.
//!
//! Landing ticks come from the generated read side's own [`crate::payload::landing_tick`], at f32 whatever the march's
//! width, so the writer and the reader place every landing on the same tick. Don't compute them here at the march's
//! width: an f64 ceiling and an f32 floor disagree where `kΔ_sync/τ` lies within an ulp of an integer, which is every
//! landing at the defaults.

use super::advance::Count;
use super::substep::Quantise;
use crate::payload::landing_tick;

/// The tick rule of one march: `Δ_sync` and `τ` at f32 for the landing ticks, `τ` at the march's width for the offsets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ticks<R> {
    delta: f32,
    tau32: f32,
    tau: R,
}

/// The tick range of interval `k`: its landing tick `lo` and the next landing's `hi`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    /// `⌈kΔ_sync/τ⌉`.
    pub lo: u32,
    /// `⌈(k + 1)Δ_sync/τ⌉`.
    pub hi: u32,
}

impl Span {
    /// The tick `lo + off`, clamped to `hi − 1`: an event inside the interval, never on the next landing's tick.
    #[inline]
    pub fn inside(&self, off: u32) -> u32 {
        let room = if self.hi > self.lo {
            self.hi - self.lo - 1
        } else {
            0
        };
        if off > room {
            self.lo + room
        } else {
            self.lo + off
        }
    }
}

impl<R: Quantise + Count + Copy> Ticks<R> {
    /// The rule for the sync quantum `delta_sync` and the tick `tau`.
    #[inline]
    pub fn new(delta_sync: R, tau: R) -> Self {
        Ticks {
            delta: delta_sync.quantise(),
            tau32: tau.quantise(),
            tau,
        }
    }

    /// The tick of landing `k`.
    #[inline]
    pub fn landing(&self, k: u32) -> u32 {
        landing_tick(k, self.delta, self.tau32)
    }

    /// The landings the tick `t` completes, the read side's `n_land`.
    #[inline]
    pub fn landings(&self, t: u32) -> u32 {
        crate::payload::landings(t, self.delta, self.tau32)
    }

    /// Interval `k`'s tick range.
    #[inline]
    pub fn span(&self, k: u32) -> Span {
        Span {
            lo: self.landing(k),
            hi: self.landing(k + 1),
        }
    }

    /// `⌊t_local/τ⌋`, the whole ticks of the interval's own clock `t_local`, clamped before the cast (a NaN gives 0).
    #[inline]
    pub fn offset(&self, t_local: R) -> u32
    where
        R: core::ops::Div<Output = R> + spirv_std::num_traits::Float,
    {
        spirv_std::num_traits::Float::floor(t_local / self.tau).whole()
    }

    /// Whether `τ` is `dt_step` itself, bit for bit: then `none`'s block `j` is tick offset `j`, with no division.
    #[inline]
    pub fn per_block(&self, dt_step: R) -> bool
    where
        R: crate::real::IeeeBits + PartialEq,
    {
        self.tau == dt_step
    }
}
