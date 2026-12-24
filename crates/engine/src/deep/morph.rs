//! A morph's patch: the blend decoded at nine points of the quad, its centre, corners and edge midpoints.
//!
//! **The slopes** are the differences between opposite edge midpoints. What a patch carries of a slope's error is that
//! error times the half-width: across the quad itself the difference is off by `f‴h²/6 + ε|x|/h`, so the patch by
//! `f‴h³/6 + ε|x|`, far under its curvature error `½f″h²`, at any depth. Don't take a small fixed step instead: it reads
//! past the quad's edge, and at depth a slope exact to the last bit places the samples no better.
//!
//! **The check.** The blend's ends may have no slope, its great circle turns fast near opposite shapes, and any of its
//! maps may kink in the quad, so a patch is taken only where it is seen to hold: at the eight outer points it is within
//! [`MISS`] of the distance between neighbouring samples of the exact decode. A straight kink across the quad cuts off
//! an outer point, and a conical one leaves the centre out. For a quadratic error, what the points bound by `M` stays
//! under `1.5·M` over the quad. What the check cannot see is f64's own rounding between the points: past the depth where
//! that is a visible part of a step, near level 35, the exact decode jumps as much as the patch misses it. Don't check the corners alone: `u² − v²`, the error of a conformal map, is 0 there.
//!
//! A quad with no patch is evaluated sample by sample ([`cover`]).

use std::num::NonZeroUsize;

use kernel::decode::Ic;
use kernel::slope::Components;
use kernel::stage::decode::DecodeOut;

use super::linearise::{assemble, components, Linearised, Refusal};
use super::patch::delta;
use crate::blend_cover::{bits, cover_at, Cover};
use crate::forward_table::build_with;
use crate::path::blend::{Blend, Flags, Leaves, Pixel};
use crate::path::PathError;
use crate::quadtree::resolve::nan_max;

/// The most a patch may miss the exact decode by at an outer point, over the distance between neighbouring samples.
pub const MISS: f64 = ledger::constants::MORPH_PATCH_MISS.number();

/// The outer points, as multiples of the half-widths: the edge midpoints `±u`, `±v`, then the corners.
pub(super) fn outer() -> [[f64; 2]; 8] {
    [
        [1.0, 0.0],
        [-1.0, 0.0],
        [0.0, 1.0],
        [0.0, -1.0],
        [1.0, 1.0],
        [-1.0, 1.0],
        [1.0, -1.0],
        [-1.0, -1.0],
    ]
}

/// A morph quad's nine decodes.
#[derive(Clone, Debug, PartialEq)]
pub struct Probe {
    /// The centre's.
    pub centre: DecodeOut<f64>,
    /// The outer points': their offsets as f64 holds them, and their components.
    pub outer: [([f64; 2], Components); 8],
    /// The quad's half-widths, in the frame's address.
    pub half: [f64; 2],
    /// The blend's flags, one set over all nine.
    pub flags: Flags,
}

impl Probe {
    /// Decodes `blend` at the nine points of the quad about the address `centre`.
    pub fn of<L: Leaves>(
        blend: &Blend,
        leaves: &L,
        centre: [f64; 2],
        half: [f64; 2],
    ) -> Result<Self, Refusal> {
        if let Some(lock) = blend.lock() {
            // The frame holds its pinned state's stored words at the pin, bit for bit, which a patch would round.
            let at = blend.address(centre);
            // At least the quad's half-diagonal, whatever the turn.
            let reach = half[0] + half[1];
            if (0..2).all(|k| (at[k] - lock.pin[k]).abs() <= reach) {
                return Err(Refusal::Pin);
            }
        }
        let decode = |at: [f64; 2]| match blend.decode(leaves, at).map_err(Refusal::Path)? {
            Pixel::Blank(blank) => Err(Refusal::Blank(blank)),
            Pixel::State { decoded, flags } => {
                if let Some(d) = decoded.degenerate {
                    return Err(Refusal::Degenerate(d));
                }
                if !components(&decoded.ic).iter().all(|x| x.is_finite()) {
                    return Err(Refusal::NotFinite);
                }
                let out = DecodeOut {
                    ic: decoded.ic,
                    descriptor: decoded.descriptor,
                    degenerate: None,
                };
                Ok((out, flags))
            }
        };
        let (x0, flags) = decode(centre)?;
        let mut decoded = [([0.0; 2], [0.0; 15]); 8];
        for (point, s) in decoded.iter_mut().zip(outer()) {
            let at = [0, 1].map(|k| centre[k] + s[k] * half[k]);
            let (out, own) = decode(at)?;
            if own != flags {
                return Err(Refusal::Flags);
            }
            *point = ([0, 1].map(|k| at[k] - centre[k]), components(&out.ic));
        }
        Ok(Probe {
            centre: x0,
            outer: decoded,
            half,
            flags,
        })
    }

    /// `[∂/∂u, ∂/∂v]` across the quad, over the step f64 took.
    pub fn slopes(&self) -> [Components; 2] {
        [0, 1].map(|axis| {
            let [(d1, x1), (d0, x0)] = [self.outer[2 * axis], self.outer[2 * axis + 1]];
            core::array::from_fn(|k| (x1[k] - x0[k]) / (d1[axis] - d0[axis]))
        })
    }

    /// The patch with `slopes`, refused where it misses an outer point by more than [`MISS`] of the distance between
    /// neighbouring samples of a quad of `size`.
    pub fn admit(&self, slopes: [Components; 2], size: [usize; 2]) -> Result<Linearised, Refusal> {
        let patch = assemble(self.centre, slopes, self.half)?;
        // The distances are the exact decodes', not `slopes`': a slope too long would widen its own allowance.
        let exact = self.slopes();
        let apart = [0, 1].map(|k| largest(&exact[k]) * 2.0 * self.half[k] / size[k] as f64);
        let step = -nan_max(-apart[0], -apart[1]);
        let miss = self
            .outer
            .iter()
            .map(|(d, x)| {
                let p = components(&patch.at(*d).ic);
                largest(&core::array::from_fn(|k| p[k] - x[k]))
            })
            .fold(0.0, nan_max);
        // Written so that a distance of 0, a flat direction, and a NaN refuse.
        if miss < MISS * step {
            Ok(patch)
        } else {
            Err(Refusal::Bent(miss / step))
        }
    }
}

/// The largest component, NaN where one is.
fn largest(x: &Components) -> f64 {
    x.iter().fold(0.0, |m, x| nan_max(m, x.abs()))
}

/// The patch of a morph's quad of `size` samples about the address `centre`, or why it has none.
pub fn linearise_morph<L: Leaves>(
    blend: &Blend,
    leaves: &L,
    centre: [f64; 2],
    half: [f64; 2],
    size: [usize; 2],
) -> Result<Linearised, Refusal> {
    let probe = Probe::of(blend, leaves, centre, half)?;
    probe.admit(probe.slopes(), size)
}

/// A morph quad's records and masks, as [`crate::blend_cover::cover`] writes them, from its patch where it has one and
/// from every sample's own decode where it has none; and why it had none.
pub fn cover<L: Leaves + Sync>(
    blend: &Blend,
    leaves: &L,
    centre: [f64; 2],
    half: [f64; 2],
    size: [usize; 2],
    threads: NonZeroUsize,
) -> Result<(Cover, Option<Refusal>), PathError> {
    let patched = Probe::of(blend, leaves, centre, half)
        .and_then(|probe| Ok((probe.admit(probe.slopes(), size)?, probe.flags)));
    match patched {
        Ok((patch, flags)) => {
            let samples = size[0] * size[1];
            let words = build_with(samples, threads, |i| -> Result<Ic<f64>, PathError> {
                Ok(patch.at(delta(half, size, i)).ic)
            })?;
            let cover = Cover {
                size,
                words,
                mask: vec![bits(flags); samples],
            };
            Ok((cover, None))
        }
        Err(why) => {
            let at = |i| {
                let d = delta(half, size, i);
                [centre[0] + d[0], centre[1] + d[1]]
            };
            Ok((cover_at(blend, leaves, size, threads, at)?, Some(why)))
        }
    }
}
