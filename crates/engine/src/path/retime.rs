//! Re-timing a blend for constant visual speed (design § 17.9): `s_path = g(ease(u))`, `g` a table from arc length to
//! the path parameter, so easing governs when a frame is shown and `g` only removes the distortion in how fast the
//! picture moves along the path. It is the blend's: every eased window field keeps `s`, and a segment of another family
//! carrying a table refuses to be shown.
//!
//! **The measure.** Arc length is read on the [`PROBE_SIDE`]² grid of pixel centres at [`KNOTS`] knots `s = j/32`, as the
//! chord between consecutive knots' decoded blocks ([`Blocks::vector`], the blocks' own metric, the fold indicator's),
//! aggregated as the root mean square over the probes that carry a state at every knot. The decoded pixel is what a
//! frame shows, so a held mass or a tie that slows the picture is measured; the forward map's blocks alone would give a
//! constant speed by construction. Don't read the canonical state's positions instead: its frame turns where `ρ = 0`,
//! and the table would read that gauge jump as motion. The ends are the end rule's own pixels (§ 17.4).
//!
//! **The table.** `F_j` is the arc length to knot `j` as a share of the whole; `g` runs piecewise-linearly through
//! `(F_j, j/32)`, pinned at `g(0) = 0` and `g(1) = 1` exactly. A stretch where nothing moves repeats an `F`, so its
//! knot is dropped and `g` crosses it in one piece. It is a pure function of `(A, B, path)` in f64 on the CPU, and its
//! hash, [`Retime::hash`], is what a frame's record holds: the table is recomputed from the record's ends and
//! compared, never stored in its place.

use ledger::constants::{PATH_PROBE_SIDE, RETIME_KNOTS};
use serde::{Deserialize, Serialize};

use super::align;
use super::blend::{Blend, Blocks, Leaves, Pixel};
use super::timing::MonotoneTable;
use super::{Align, BlendPath, PathError, View};

/// The probe grid's side, the register's.
pub const PROBE_SIDE: usize = PATH_PROBE_SIDE.number() as usize;

/// The table's knots, the register's.
pub const KNOTS: usize = RETIME_KNOTS.number() as usize;

/// The probe grid: the `PROBE_SIDE²` pixel centres, row-major from the bottom-left.
pub fn probe_grid() -> Vec<[f64; 2]> {
    let c = |i: usize| (i as f64 + 0.5) / PROBE_SIDE as f64;
    (0..PROBE_SIDE * PROBE_SIDE)
        .map(|k| [c(k % PROBE_SIDE), c(k / PROBE_SIDE)])
        .collect()
}

/// The decoded blocks the blend `a → b` on `path`, `b` aligned by `align`, shows at each probe at the path parameter
/// `s`; `None` where the pixel is blank.
fn decoded_blocks<L: Leaves>(
    blend: &Blend,
    leaves: &L,
    probes: &[[f64; 2]],
) -> Result<Vec<Option<[f64; 9]>>, PathError> {
    probes
        .iter()
        .map(|p| {
            Ok(match blend.decode(leaves, *p)? {
                Pixel::State { decoded, .. } => Some(Blocks::of(&decoded.ic).vector()),
                Pixel::Blank(_) => None,
            })
        })
        .collect()
}

/// The chord lengths between consecutive path parameters `s`: for each interval, the root mean square over the probes
/// that carry a state at every parameter of the chord's Euclidean distance between the decoded blocks. Zero where no
/// probe carries a state throughout.
pub fn chord_lengths<L: Leaves>(
    a: &View,
    b: &View,
    path: BlendPath,
    align: Option<&Align>,
    leaves: &L,
    s: &[f64],
) -> Result<Vec<f64>, PathError> {
    let probes = probe_grid();
    let frames: Vec<_> = s
        .iter()
        .map(|s| decoded_blocks(&align::blend_at(a, b, path, align, *s)?, leaves, &probes))
        .collect::<Result<_, _>>()?;
    let carried: Vec<bool> = (0..probes.len())
        .map(|p| frames.iter().all(|f| f[p].is_some()))
        .collect();
    let count = carried.iter().filter(|c| **c).count();
    Ok(frames
        .windows(2)
        .map(|w| match count {
            0 => 0.0,
            n => {
                let sum: f64 = (0..probes.len())
                    .filter(|p| carried[*p])
                    .map(|p| {
                        let (x, y) = (w[0][p].expect("carried"), w[1][p].expect("carried"));
                        x.iter()
                            .zip(&y)
                            .map(|(x, y)| (y - x) * (y - x))
                            .sum::<f64>()
                    })
                    .sum();
                (sum / n as f64).sqrt()
            }
        })
        .collect())
}

/// The speed spread of a run of chords: the largest over the median. 1 where every chord is equal, and where the median
/// is 0, the largest itself is read as infinite unless every chord is 0.
pub fn spread(chords: &[f64]) -> f64 {
    let mut sorted = chords.to_vec();
    sorted.sort_by(f64::total_cmp);
    let median = match sorted.len() {
        0 => return 1.0,
        n if n % 2 == 1 => sorted[n / 2],
        n => 0.5 * (sorted[n / 2 - 1] + sorted[n / 2]),
    };
    let largest = sorted[sorted.len() - 1];
    match (largest, median) {
        (0.0, _) => 1.0,
        (l, 0.0) => l / f64::MIN_POSITIVE,
        (l, m) => l / m,
    }
}

/// A blend's re-timing table `g` and its hash.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Retime {
    hash: u64,
    g: MonotoneTable,
}

impl Retime {
    /// The table of the blend `a → b` on `path`, `b` aligned by `align`, read through `leaves`: a pure function of the
    /// four.
    pub fn build<L: Leaves>(
        a: &View,
        b: &View,
        path: BlendPath,
        align: Option<&Align>,
        leaves: &L,
    ) -> Result<Self, PathError> {
        let steps = KNOTS - 1;
        let s: Vec<f64> = (0..KNOTS).map(|j| j as f64 / steps as f64).collect();
        let chords = chord_lengths(a, b, path, align, leaves, &s)?;
        let total: f64 = chords.iter().sum();
        let mut knots = vec![(0.0, 0.0)];
        if total > 0.0 && total.is_finite() {
            let mut arc = 0.0;
            for (j, chord) in chords.iter().enumerate().take(steps - 1) {
                arc += chord;
                let u = arc / total;
                if u > knots[knots.len() - 1].0 && u < 1.0 {
                    knots.push((u, s[j + 1]));
                }
            }
        }
        knots.push((1.0, 1.0));
        let g = MonotoneTable::new(knots)?;
        Ok(Retime {
            hash: hash_of(&g),
            g,
        })
    }

    /// The path parameter at arc-length share `x`: exactly 0 at 0 and exactly 1 at 1.
    pub fn g(&self, x: f64) -> f64 {
        self.g.eval(x)
    }

    /// The table's hash: [`ledger::version::fnv1a64`] of its knots' bits, in order.
    pub fn hash(&self) -> u64 {
        self.hash
    }

    /// The table's knots `(arc share, path parameter)`.
    pub fn knots(&self) -> &[(f64, f64)] {
        self.g.knots()
    }
}

/// The hash of a table: its knots' bits, little-endian, in order.
fn hash_of(g: &MonotoneTable) -> u64 {
    let bytes: Vec<u8> = g
        .knots()
        .iter()
        .flat_map(|(u, s)| {
            u.to_bits()
                .to_le_bytes()
                .into_iter()
                .chain(s.to_bits().to_le_bytes())
        })
        .collect();
    ledger::version::fnv1a64(&bytes)
}
