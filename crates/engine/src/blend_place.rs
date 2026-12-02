//! Placement on a blend chart: `kernel::encode::place`'s nearest-point route on the blend's f64 forward map
//! ([`Blend::forward`]), and the ends answered by the end chart's own route.
//!
//! **The map** ([`BlendMap`]): a pixel address to the blend's nine block coordinates, the metric `place` measures in,
//! with the slopes by central differences, the stand-in the lock's re-solve uses too ([`path::anchor`]): a blend has no
//! exact slopes yet.
//!
//! **The ends are exact** (§ 17.4, § 10.6): at `s = 0` and `s = 1`, selected exactly, [`place_blend`] returns the end
//! chart's own answer, bit for bit, never the blend's nearest point.
//!
//! The plan is unclear here (an end's answer is in its chart's own coordinates, a blend's in the frame's address, and
//! the two differ by the end's window); chose to return the end's answer as it is, so a blend whose ends' windows are the
//! unit square, as a latent plane's is, reads the same at the ends and between, because the bitwise answer is what the
//! plan asks for.

use kernel::chart::lock_solve::{central_difference, Map as SolveMap};
use kernel::decode::Ic;
use kernel::encode::place::{Forward as PlaceForward, Nearest, Place, Placement, Settings};
use kernel::encode::SimplexClamp;
use kernel::generated::links::Selection;

use crate::path::blend::{Blend, Forward, Leaves};

/// A blend frame as a forward map into the block coordinates.
pub struct BlendMap<'a, L> {
    /// The frame.
    pub blend: &'a Blend,
    /// The resolver of its leaves.
    pub leaves: &'a L,
    /// The step of the central-difference slopes, in the address: the caller's.
    pub step: f64,
}

impl<L: Leaves> SolveMap<f64, 9> for BlendMap<'_, L> {
    fn value(&self, x: [f64; 2]) -> Option<[f64; 9]> {
        match self.blend.forward(self.leaves, x) {
            Ok(Forward::Point { blocks, .. }) => {
                let v = blocks.vector();
                v.iter().all(|c| c.is_finite()).then_some(v)
            }
            _ => None,
        }
    }

    fn jacobian(&self, x: [f64; 2]) -> Option<[[f64; 9]; 2]> {
        central_difference(|p| self.value(p), x, self.step)
    }
}

impl<L: Leaves> PlaceForward for BlendMap<'_, L> {}

/// Where `state` is on `blend`: the end's own route at `s = 0` (`ends.0`) and `s = 1` (`ends.1`), exactly; the nearest
/// point of the blend's forward map from `seeds` between, its slopes by differences of `step`.
pub fn place_blend<S, L, A, B, const K: usize>(
    blend: &Blend,
    leaves: &L,
    ends: (&A, &B),
    step: f64,
    state: &Ic<f64>,
    seeds: &[[f64; 2]; K],
    settings: &Settings,
) -> Placement<K>
where
    S: Selection,
    S::MassLink: SimplexClamp,
    L: Leaves,
    A: Place,
    B: Place,
{
    if blend.s() == 0.0 {
        return ends.0.place::<S, K>(state, seeds, settings);
    }
    if blend.s() == 1.0 {
        return ends.1.place::<S, K>(state, seeds, settings);
    }
    Nearest(BlendMap {
        blend,
        leaves,
        step,
    })
    .place::<S, K>(state, seeds, settings)
}
