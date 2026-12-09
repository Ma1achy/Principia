//! The closure registers and their departure gate (payload §1 and § "Why closure is here, at this width,
//! unconditionally"; dd_generation_root §3.4; dd_validation_orbits §6): two registers and one bit, no
//! array and no history.
//!
//! **What they hold.** `closure_min` is the running minimum of the shape-sphere chord `|n̂(t) − n̂(0)|`, the IC's shape
//! `n̂(0)`, so rotation is quotiented out and relative periodic orbits count; `closure_step` is the completed-step count
//! at which it was taken, the period label, an exact u16 as `t_dmin_step` (payload §2). Each is a register in the march,
//! `if d < closure_min { closure_min = d; closure_step = k }`, compared on squares: the sample's `d²` against the square
//! of the stored minimum, `d² < closure_min²`, strict, so a later chord must come in below the stored one to move the
//! step. The stored minimum is `√(d²)` rounded, so its square may differ from the `d²` it was taken from in the last
//! bit, and a chord that recurs to that last bit can move the step or not; a resumed march compares against the same
//! stored bits, so the split and the uninterrupted march agree.
//!
//! **The departure gate and the turn.** The chord is trivially 0 at `t = 0`, and the first sample past `δ_dep` is a
//! chord only just over it, so neither can be the minimum: a minimum started at departure would read about `δ_dep` for
//! every run that leaves. The minimum starts once the shape has left and turned back. Departure is a latched fact,
//! `sample_descriptor` bit 15, sticky: set at the first sample whose chord exceeds `δ_dep`, never cleared; the `δ_dep` is
//! the register's `delta_dep`, a chord on the unit sphere, so a pure number and the rule gauge-covariant. The turn is
//! the first sample after the departed one whose chord is below the previous sample's. That sample takes the minimum
//! unconditionally; every later one takes it by the rule above. Samples before the turn, however close to `n̂(0)` they
//! come, are ignored. Both tests are on the squared chord, `d² > δ_dep²` for departure, `d² < prev²` for the turn and
//! `d² < closure_min²` after it, so no `√` decides any; the stored minimum is `√(d²)`. A sample whose `d²` is not
//! finite (tested on its bits: the shape point broke) is no sample: it neither departs, turns nor moves the minimum,
//! and the sample after it has no previous chord to fall from, so it cannot turn.
//!
//! **No state beyond the three registers.** The previous chord is not stored: the previous shape point is the readout's
//! (`super::shape::Readout`), which a resumed march recomputes from the stored positions, the same function of the same
//! bits as the uninterrupted march's, so the previous chord is too. The turned bit is `closure_step ≠ 0`: a sample's
//! step is the completed-step count, at least 1, so a taken minimum always has a step. The step is stored in 16 bits, so
//! a horizon past 65535 steps would store step 65536 as 0 and read as not turned: don't raise the cap without a bit for
//! it. The descriptor has no free bit, and none is needed.
//!
//! **Before the turn** the registers hold the minimum of an empty set: `closure_min` `+∞` and `closure_step` 0, as
//! `d_min`'s unset value is `+∞`, whether or not the shape has departed; a reader tells the case from the `+∞`, not from
//! the departed bit. The march never forms or compares against that `+∞` (gpu_determinism_note § "The discipline",
//! rule 4): before the turn the in-march minimum is a finite placeholder, never read, the comparand is chosen by
//! `closure_step` before any arithmetic, and the stored `+∞` is formed from its bits where the minimum is not taken,
//! when it is stored (`IeeeBits::or_pos_inf`, as `driver::latch` forms `d_min`'s). A resumed march reloads that stored
//! `+∞` with `closure_step` 0, and so never reads it either.
//!
//! **Parity tier.** The departed bit and `closure_step` follow from the float chord, so they are Tier N/S with
//! `closure_min`, not Tier B (parity contract § "Tier B").

use super::welford::chord2;
use crate::real::IeeeBits;
use crate::Real;
use spirv_std::num_traits::Float;

/// The closure registers and the departed bit of one sample (payload §1, §2).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Closure<R> {
    /// `closure_min`: the least chord `|n̂(t) − n̂(0)|` since the shape turned back. Before the turn, unread: a fresh
    /// sample's holds the largest finite `R`, a resumed one's the stored `+∞`, and [`Closure::stored_min`] gives the
    /// stored `+∞` (the module's note).
    pub min: R,
    /// `closure_step`: the completed-step count at which [`Closure::min`] was taken; 0 before the turn.
    pub step: u32,
    /// The departed bit: whether the chord has exceeded `δ_dep`.
    pub departed: bool,
}

impl<R: Real + Float + IeeeBits> Closure<R> {
    /// A fresh sample's: not departed, the minimum of an empty set (the module's note), its in-march placeholder the
    /// largest finite `R`, never read.
    #[inline]
    pub fn fresh() -> Self {
        Closure {
            min: R::max_value(),
            step: 0,
            departed: false,
        }
    }

    /// Whether the minimum is taken: the shape has turned back. A taken minimum has a step of at least 1.
    #[inline]
    pub fn turned(&self) -> bool {
        self.step != 0
    }

    /// The registers after the sample at the shape point `n`, taken at the completed-step count `step`, the previous
    /// sample's shape point `n_prev`, against the IC's shape `n_0` and the threshold `delta_dep`: departure latched
    /// where the squared chord exceeds `delta_dep²`; then the first sample whose squared chord is below the previous
    /// one's, if the shape had departed before it, is the minimum, and after it a sample whose squared chord is below
    /// the square of the minimum. A non-finite squared chord is no sample.
    #[inline]
    #[must_use]
    pub fn sample(self, n: [R; 3], n_prev: [R; 3], n_0: [R; 3], step: u32, delta_dep: R) -> Self {
        let d2 = chord2(n, n_0);
        let prev2 = chord2(n_prev, n_0);
        let finite = !d2.non_finite_bits();
        let departed = self.departed || (finite && d2 > delta_dep * delta_dep);
        // The minimum held before the turn is unread, a resumed march's the stored `+∞`, so the comparand is chosen
        // before any arithmetic: the held minimum's square once taken; before, the previous chord's square, where the
        // shape had already departed and that chord is finite (0 compares below nothing).
        let turned = self.turned();
        let held = if turned { self.min } else { R::zero() };
        let from = if self.departed && !prev2.non_finite_bits() {
            prev2
        } else {
            R::zero()
        };
        let comparand = if turned { held * held } else { from };
        if finite && d2 < comparand {
            Closure {
                min: Float::sqrt(d2),
                step,
                departed,
            }
        } else {
            Closure { departed, ..self }
        }
    }

    /// `closure_min` as stored: the minimum once the shape has turned back, `+∞` before, formed from its bits (the
    /// module's note).
    #[inline]
    pub fn stored_min(&self) -> R {
        self.min.or_pos_inf(!self.turned())
    }
}
