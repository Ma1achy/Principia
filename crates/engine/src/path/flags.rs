//! A frame's flags (design § 17.11, "Seams and degenerate frames"): the Gram factor of the forward map on the probe
//! grid, `√det(JᵀJ)` with `J = ∂Y/∂(u, v)` by differences, and what it says about the frame.
//!
//! - **`degenerate`**: some probe's area is below [`GRAM_LOW_RATIO`] of the frame's median or above [`GRAM_HIGH_RATIO`] of
//!   it. The low side is a frame that squashes (a collapse toward a line or point); the high side is the vortex round an
//!   antipodal tie (§ 17.2), where the great circle's direction swings through every value in a few pixels.
//! - **`seam`**: between two frames a knot apart, the share of probes outside the band jumps by more than
//!   [`SEAM_JUMP`].
//!
//! `Y` is the blocks `(μ₁, μ₂, n̂, p_ρ, p_λ)` ([`Blocks::vector`]) in their own Euclidean metric, the fold indicator's:
//! they carry no gauge, which the canonical state's positions do not (its frame turns where `ρ = 0`, and a metric on
//! them would read that turn as area). The mass-weighted metric on the `I = 1` state is not used for that reason.
//! It is unsigned: a fold reads as a zero crossing, which a coarse grid can step over, so this is a flag and not a
//! proof; the signed fold indicator ([`super::blend::fold_indicator`]) is the other half.

use ledger::constants::{GRAM_HIGH_RATIO, GRAM_LOW_RATIO, SEAM_JUMP};

use super::align;
use super::blend::{Blend, Forward, Leaves};
use super::retime::{KNOTS, PROBE_SIDE};
use super::{Align, BlendPath, PathError, View};

const LOW: f64 = GRAM_LOW_RATIO.number();
const HIGH: f64 = GRAM_HIGH_RATIO.number();
const JUMP: f64 = SEAM_JUMP.number();

/// The Gram factor of a frame on the probe grid.
#[derive(Clone, Debug, PartialEq)]
pub struct Gram {
    /// Per probe, row-major from the bottom-left: the area `√det(JᵀJ)`, `None` where the probe or a probe of its
    /// stencil is blank.
    pub area: Vec<Option<f64>>,
    /// The median of the defined areas; 0 where none is defined.
    pub median: f64,
    /// How many defined probes are below [`GRAM_LOW_RATIO`] of the median (an area of exactly 0 included).
    pub low: usize,
    /// How many defined probes are above [`GRAM_HIGH_RATIO`] of the median.
    pub high: usize,
    /// How many probes lie on the great circle's antipodal tie.
    pub ties: usize,
}

impl Gram {
    /// How many probes have an area.
    pub fn defined(&self) -> usize {
        self.area.iter().flatten().count()
    }

    /// The frame is `degenerate`: some probe is outside the band round the median. A frame whose median area is 0 is
    /// degenerate where it has any defined probe (a map constant over the window), and one with no defined probe is
    /// not: it has nothing to flag.
    pub fn degenerate(&self) -> bool {
        self.low + self.high > 0
    }

    /// The share of the grid's probes outside the band.
    pub fn outside(&self) -> f64 {
        (self.low + self.high) as f64 / self.area.len() as f64
    }
}

/// The Gram factor of the blend `blend` on the probe grid.
pub fn gram<L: Leaves>(blend: &Blend, leaves: &L) -> Result<Gram, PathError> {
    let n = PROBE_SIDE;
    let centre = |i: usize| (i as f64 + 0.5) / n as f64;
    let mut y: Vec<Option<[f64; 9]>> = Vec::with_capacity(n * n);
    let mut ties = 0;
    for j in 0..n {
        for i in 0..n {
            y.push(match blend.forward(leaves, [centre(i), centre(j)])? {
                Forward::Point {
                    blocks,
                    antipodal_tie,
                } => {
                    ties += usize::from(antipodal_tie);
                    Some(blocks.vector())
                }
                Forward::Blank(_) => None,
            });
        }
    }
    Ok(gram_of(n, &y, ties))
}

/// The Gram factor of a map sampled on an `n × n` grid of pixel centres, row-major from the bottom-left, `None` where it
/// has none: central differences, one-sided at the edges, in the pixel's `[0,1]²` units.
pub fn gram_of(n: usize, y: &[Option<[f64; 9]>], ties: usize) -> Gram {
    assert_eq!(y.len(), n * n, "one value a probe");
    let step = 1.0 / n as f64;
    let diff = |lo: usize, hi: usize, span: f64| -> Option<[f64; 9]> {
        let (a, b) = (y[lo]?, y[hi]?);
        Some(std::array::from_fn(|k| (b[k] - a[k]) / span))
    };
    let at = |i: usize, j: usize| j * n + i;
    let area: Vec<Option<f64>> = (0..n * n)
        .map(|k| {
            let (i, j) = (k % n, k / n);
            let (il, ih) = (i.saturating_sub(1), (i + 1).min(n - 1));
            let (jl, jh) = (j.saturating_sub(1), (j + 1).min(n - 1));
            let u = diff(at(il, j), at(ih, j), (ih - il) as f64 * step)?;
            let v = diff(at(i, jl), at(i, jh), (jh - jl) as f64 * step)?;
            let dot = |a: &[f64; 9], b: &[f64; 9]| a.iter().zip(b).map(|(p, q)| p * q).sum::<f64>();
            Some(
                (dot(&u, &u) * dot(&v, &v) - dot(&u, &v) * dot(&u, &v))
                    .max(0.0)
                    .sqrt(),
            )
        })
        .collect();
    let mut defined: Vec<f64> = area.iter().flatten().copied().collect();
    defined.sort_by(f64::total_cmp);
    let median = match defined.len() {
        0 => 0.0,
        m if m % 2 == 1 => defined[m / 2],
        m => 0.5 * (defined[m / 2 - 1] + defined[m / 2]),
    };
    let low = defined.iter().filter(|a| **a < LOW * median).count();
    let high = defined.iter().filter(|a| **a > HIGH * median).count();
    // A median of 0 puts every positive area above the band and no zero below it; a map constant over the window has
    // only zeros, and is flagged as the whole grid squashed.
    let low = match median == 0.0 && !defined.is_empty() && high == 0 {
        true => defined.len(),
        false => low,
    };
    Gram {
        area,
        median,
        low,
        high,
        ties,
    }
}

/// Whether two frames a knot apart have a `seam` between them: the share of probes outside the band changes by more than
/// [`SEAM_JUMP`].
pub fn seam(before: &Gram, after: &Gram) -> bool {
    (after.outside() - before.outside()).abs() > JUMP
}

/// A knot's flags.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameFlags {
    /// The path parameter.
    pub s: f64,
    /// The frame is `degenerate`.
    pub degenerate: bool,
    /// The share of probes outside the Gram band.
    pub outside: f64,
    /// A `seam` lies between the previous knot's frame and this one.
    pub seam: bool,
    /// How many probes lie on the great circle's antipodal tie, a declared seam.
    pub ties: usize,
}

/// The flags of the blend `a → b` on `path`, `b` aligned by `align`, at each knot `s = j/32`. The ends' frames carry the
/// ends' own maps; a seam is read between neighbours.
pub fn along<L: Leaves>(
    a: &View,
    b: &View,
    path: BlendPath,
    align: Option<&Align>,
    leaves: &L,
) -> Result<Vec<FrameFlags>, PathError> {
    let mut out: Vec<FrameFlags> = Vec::with_capacity(KNOTS);
    let mut previous: Option<Gram> = None;
    for j in 0..KNOTS {
        let s = j as f64 / (KNOTS - 1) as f64;
        let g = gram(&align::blend_at(a, b, path, align, s)?, leaves)?;
        out.push(FrameFlags {
            s,
            degenerate: g.degenerate(),
            outside: g.outside(),
            seam: previous.as_ref().is_some_and(|p| seam(p, &g)),
            ties: g.ties,
        });
        previous = Some(g);
    }
    Ok(out)
}
