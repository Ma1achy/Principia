//! The Burrau integer lattice (chart_reference §4.5; lowering appendix): both axes quantised, a pixel `(u, v)` falling in
//! the cell of integers `(m, n)`, `m = ⌈u·M⌉` along the first axis and `n = ⌈v·M⌉` along the second (`M = m_max`, a
//! pixel at 0 in cell 1). A cell is a system only in lowest terms below the diagonal: `n < m` and `gcd(m, n) = 1`, the
//! lowest-terms rule that makes the lattice `system_image: bijective` (one address per ray). Its decode is the Burrau
//! system at `ν = n/m` at rest, as the Euclid plane's at the same `ν` ([`super::burrau::decode_plane`]'s embed).
//!
//! **Per-cell dispatch.** Every pixel of a cell decodes to one state, so the host decodes and integrates one sample per
//! valid cell and broadcasts it ([`BurrauLattice::cells`]); the fragment preset decodes per pixel and the cell's
//! constancy shows.
//!
//! **An invalid cell.** The plan is unclear here: it names the validity check but not what an invalid cell decodes to;
//! chose `ν` clamped into `[1/M, (M − 1)/M]`, because a decode must be total, while [`Chart::validate`] rejects the
//! cell and no per-cell dispatch integrates it.
//!
//! The plan is unclear here; chose to keep this chart out of [`super::REGISTRY`], as [`super::ThirdBody`] is, because a
//! registry name also brings a digest row, an edge row and a saved-chart parent index, none of which the plan gives it.
//!
//! The gcd is a bounded `while`, as the GPU build holds every loop to.

use spirv_std::num_traits::{Float, NumCast};

use super::burrau::{embed, in_family, sanity, unread, RestBlocks};
use super::{Chart, ChartDecode, ChartOut, Constraint, SystemImage, ValidationResult};
use crate::burrau as family;
use crate::decode::{self, Decoded};
use crate::generated::links::{LinkReal, Selection};
use crate::payload::PayloadReal;

use super::invariant::WarpReal;

/// The chart's name, as [`Chart::name`] reports it.
pub const NAME: &str = "BurrauLattice";

/// The lattice chart: its cells run `1..=m_max` on each axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BurrauLattice<P> {
    /// `M`, an integer-valued count of cells along each axis, `2 ≤ M ≤ 64`.
    pub m_max: P,
}

/// The cell index of the coordinate `x ∈ [0, 1]` among `m_max` cells: `⌈x·M⌉` clamped into `1..=M`.
#[inline]
pub fn index<F: Float>(m_max: F, x: F) -> u32 {
    let cells = m_max.to_u32().unwrap_or(1);
    let k = (x * m_max).ceil().to_u32().unwrap_or(1);
    let k = if k < 1 { 1 } else { k };
    if k > cells {
        cells
    } else {
        k
    }
}

/// `gcd(a, b)` by Euclid's steps, at most 64 of them (two integers at most 64 take under 10).
#[inline]
pub fn gcd(a: u32, b: u32) -> u32 {
    let (mut x, mut y, mut i) = (a, b, 0u32);
    while i < 64 && y != 0 {
        let r = x % y;
        x = y;
        y = r;
        i += 1;
    }
    x
}

/// Whether the cell `(m, n)` is a system: below the diagonal and in lowest terms.
#[inline]
pub fn valid(m: u32, n: u32) -> bool {
    n < m && gcd(m, n) == 1
}

impl<P: Copy> BurrauLattice<P> {
    /// The cell `(m, n)` of the pixel `(u, v)`.
    #[inline]
    pub fn cell<F: Float + From<P>>(&self, u: F, v: F) -> (u32, u32) {
        let m_max = <F as From<P>>::from(self.m_max);
        (index(m_max, u), index(m_max, v))
    }

    /// The shape coordinate of the cell of `(u, v)`: `n/m`, clamped into `[1/M, (M − 1)/M]` (the module's note).
    #[inline]
    pub fn nu<F: Float + From<P>>(&self, u: F, v: F) -> F {
        let m_max = <F as From<P>>::from(self.m_max);
        let (m, n) = self.cell(u, v);
        let nu = <F as NumCast>::from(n).unwrap_or(F::one())
            / <F as NumCast>::from(m).unwrap_or(F::one());
        let (lo, hi) = (F::one() / m_max, (m_max - F::one()) / m_max);
        if nu < lo {
            lo
        } else if nu > hi {
            hi
        } else {
            nu
        }
    }

    /// The `system_image`: bijective, the lowest-terms rule's (the module's note).
    #[inline]
    pub fn system_image(&self) -> SystemImage {
        SystemImage::Bijective
    }
}

impl<P: Copy> BurrauLattice<P>
where
    f64: From<P>,
{
    /// The valid cells, each with the centre of its pixels `(u, v)`: the per-cell dispatch's samples.
    pub fn cells(&self) -> impl Iterator<Item = (u32, u32, [f64; 2])> {
        let m_max = <f64 as From<P>>::from(self.m_max);
        let last = m_max as u32;
        (1..=last).flat_map(move |m| {
            (1..=last).filter(move |&n| valid(m, n)).map(move |n| {
                let centre = |k: u32| (k as f64 - 0.5) / m_max;
                (m, n, [centre(m), centre(n)])
            })
        })
    }
}

impl<P: Copy> Chart for BurrauLattice<P>
where
    f64: From<P>,
{
    type Param = P;

    /// The zero vector, unread: the lattice's decode builds its blocks from `ν`.
    #[inline]
    fn map<F: Float + From<P>>(&self, _u: F, _v: F) -> ChartOut<F> {
        unread()
    }

    fn name(&self) -> &str {
        NAME
    }

    /// `true`: the Burrau masses follow `ν`.
    fn requires_per_pixel_mass(&self) -> bool {
        true
    }

    /// The Burrau system at the cell's `ν`, at rest.
    #[inline]
    fn decode<S, R>(&self, u: R, v: R) -> Decoded<R>
    where
        S: Selection,
        R: LinkReal + PayloadReal + From<P>,
    {
        let mut blocks = RestBlocks::new(embed(self.nu(u, v)));
        decode::decode_with(&mut blocks, &unread().z)
    }

    /// The cell is a system (lowest terms, below the diagonal), then layer 3 on its f64 decode.
    fn validate(&self, u: f64, v: f64) -> ValidationResult {
        let (m, n) = self.cell(u, v);
        if !(u.is_finite() && v.is_finite() && valid(m, n) && in_family(self.nu(u, v))) {
            return ValidationResult::Reject {
                failed: Constraint::BurrauNu,
            };
        }
        match sanity(&Chart::decode::<crate::generated::links::Defaults, f64>(
            self, u, v,
        )) {
            Some(failed) => ValidationResult::Reject { failed },
            None => ValidationResult::Valid,
        }
    }
}

impl<P: Copy> ChartDecode for BurrauLattice<P>
where
    f64: From<P>,
{
    /// The chart's own [`Chart::decode`].
    #[inline]
    fn decode_at<S, R>(&self, u: R, v: R) -> Decoded<R>
    where
        S: Selection,
        R: LinkReal + PayloadReal + WarpReal + From<P>,
    {
        Chart::decode::<S, R>(self, u, v)
    }
}

/// Whether `(m, n)` is a lowest-terms fraction below 1 whose triple is primitive (`m − n` odd): the overlay's subset.
#[inline]
pub fn primitive(m: u32, n: u32) -> bool {
    valid(m, n) && family::primitive(m, n)
}
