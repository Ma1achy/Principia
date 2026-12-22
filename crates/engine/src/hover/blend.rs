//! A trace on a blend: its states placed by the blend's nearest-point route ([`place_blend`]).
//!
//! **Which solve.** Each state is solved for from the place of the state before it, so the line follows one branch of a
//! folded frame; where there is no such place, or that solve fails, from the caller's seeds (the backwards table's
//! answers), and of the points found there the one nearest the previous state's place. Don't pass both at once: the
//! least residual would win, and the line would hop between the sheets of a fold.
//!
//! **A break is a failed solve**, never a large residual: almost every state of a run is off the blend's surface, and its
//! residual is its distance from it. A blend has no hidden coordinates, so its line has no fade.

use std::marker::PhantomData;

use kernel::decode::Ic;
use kernel::encode::place::{Place, Placement, Settings, Status};
use kernel::encode::SimplexClamp;
use kernel::generated::links::Selection;

use super::path::{Placer, Point};
use crate::blend_place::place_blend;
use crate::path::blend::{Blend, Leaves};

/// The placer of a trace on `blend`, from the arguments of [`place_blend`].
pub struct OnBlend<'a, S, L, A, B, const K: usize> {
    /// The frame.
    pub blend: &'a Blend,
    /// The resolver of its leaves.
    pub leaves: &'a L,
    /// The end charts, whose own routes answer at `s = 0` and `s = 1`.
    pub ends: (&'a A, &'a B),
    /// The step of the central-difference slopes, in the address.
    pub step: f64,
    /// Where a state with no place before it is solved for from.
    pub seeds: [[f64; 2]; K],
    /// The solve's settings.
    pub settings: Settings,
    /// The link selection.
    pub links: PhantomData<S>,
}

impl<S, L, A, B, const K: usize> OnBlend<'_, S, L, A, B, K>
where
    S: Selection,
    S::MassLink: SimplexClamp,
    L: Leaves,
    A: Place,
    B: Place,
{
    /// `state`'s placement from `seeds`.
    pub fn from<const N: usize>(&self, state: &Ic<f64>, seeds: &[[f64; 2]; N]) -> Placement<N> {
        place_blend::<S, L, A, B, N>(
            self.blend,
            self.leaves,
            self.ends,
            self.step,
            state,
            seeds,
            &self.settings,
        )
    }
}

fn distance(a: [f64; 2], b: [f64; 2]) -> f64 {
    libm::hypot(a[0] - b[0], a[1] - b[1])
}

impl<S, L, A, B, const K: usize> Placer for OnBlend<'_, S, L, A, B, K>
where
    S: Selection,
    S::MassLink: SimplexClamp,
    L: Leaves,
    A: Place,
    B: Place,
{
    fn place(&self, state: &Ic<f64>, previous: Option<[f64; 2]>) -> Point {
        let shown = |status: Status, p: [f64; 2]| {
            (status != Status::Left && p.iter().all(|c| c.is_finite())).then_some(p)
        };
        let followed = previous.and_then(|p| {
            let a = self.from(state, &[p]);
            shown(a.status, a.point)
        });
        let at = followed.or_else(|| {
            let a = self.from(state, &self.seeds);
            let nearest = previous.and_then(|q| {
                a.points[..a.count]
                    .iter()
                    .copied()
                    .min_by(|x, y| distance(*x, q).total_cmp(&distance(*y, q)))
            });
            shown(a.status, nearest.unwrap_or(a.point))
        });
        Point { at, ink: 1.0 }
    }
}
