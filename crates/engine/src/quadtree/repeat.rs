//! Quad reuse from the axes' declared repetition ([`Repetition`]): a quad whose region is an image of another's under
//! the axes' repeats is that quad's results again, never integrated twice.
//!
//! **The canonical address.** [`Repeats::image`] takes a quad address to the address that is its whole period away
//! into the first period (`[0, period)` in cells), or across a pole back to the first strip with the partner moved by
//! half its period, and says whether the quad's rows or columns run backwards there ([`Image`]). The quad cache keys on
//! it, so the image's lookup is the canonical quad's hit.
//!
//! **Reuse, never a fold.** The full chart is drawn on every axis: an image address is still a cell of the grid, filled
//! from its canonical quad through [`Image::apply`]. Nothing is hidden or dropped.
//!
//! **Whole cells only.** A period or a pole is used where it is a whole number of cells at the quad's level, decided on
//! the exact power-of-two arithmetic of the lattice (a period of `π` over a unit step is never a cell count). A partner
//! shift of half a period is a whole number of cells only from level 1 on, so a level-0 quad across a pole is not an
//! image. An axis whose repeat does not land on the lattice computes its own quads.
//!
//! **What an image shares.** The same system at the same texel: the outcome and the whole stored record are copied as
//! they are ([`FIELDS`]). A period or a pole crossing is the same system, so nothing in a record changes sign or
//! sense; a mirror is the mirror-image system and is declared on the axis but never reused. The record holds no chart
//! coordinate of the pixel it is drawn at, so a copy has none to shift.
//!
//! Don't compare the periods as `f64` equal to a cell count: a plane typed as `π` has a period within rounding of a
//! whole number of cells, which [`cells`] accepts to one part in `10⁹` of a cell, and no more.

use crate::chart_authoring::{Authored, Repetition};
use crate::contract::sim_config::{ChartId, Plane, SimConfig};
use crate::field::{Field, Stored};
use crate::field_service::Body;
use kernel::chart::Latent;

use super::QuadAddress;

/// Every per-sample field of a stored quad and what reuse does to it: the one table, pinned by a test.
pub const FIELDS: [(&str, &str); 4] = [
    ("outcome", "copied: the same system ends the same way"),
    (
        "record.sim",
        "copied: the state where the march stopped, the label and the readouts are the system's own",
    ),
    ("record.word", "copied: the symbol word is the system's"),
    ("record.ic", "copied: the decode of the same system"),
];

/// The axes' repetition, in the chart parameter `(u, v)` of the quad lattice.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Repeats {
    axes: [Repetition; 2],
}

/// An address's canonical quad and how its texels map onto it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Image {
    /// The canonical address: the quad that is computed.
    pub canonical: QuadAddress,
    /// Whether the columns (`[0]`) or the rows (`[1]`) of the image read the canonical quad backwards: a pole reflects
    /// its axis.
    pub reverse: [bool; 2],
}

/// `x · 2^level` where it is a whole number to one part in `10⁹` of a cell: a repeat's length in cells. A level above
/// the root has cells smaller than the root's, one below it larger, so a period that is a whole number of cells at one
/// level may be a fraction of one at the next coarser.
fn cells(x: f64, level: i32) -> Option<i64> {
    let c = x * super::pow2(level);
    let whole = c.round();
    (c.is_finite() && (c - whole).abs() <= 1e-9 && whole.abs() < 2f64.powi(52))
        .then_some(whole as i64)
}

impl Repeats {
    /// No axis repeats.
    pub fn none() -> Self {
        Self {
            axes: [Repetition::none(); 2],
        }
    }

    /// Axes that repeat as `axes`, the chart parameter's `(u, v)`.
    pub fn new(axes: [Repetition; 2]) -> Self {
        Self { axes }
    }

    /// The repetition of the chart `id` over `plane`. Only the latent chart declares one: its axes are the plane's
    /// directions. Don't read `plane` on another chart: a third-body, mass-simplex or invariant chart holds a
    /// plane it does not use, and its axes' periods are not the latent ones.
    pub fn of_chart(id: &ChartId, plane: &Plane) -> Self {
        match id {
            ChartId::Latent => Self::of_plane(plane),
            _ => Self::none(),
        }
    }

    /// The repetition of the chart `sim` names, over its plane.
    pub fn of_sim(sim: &SimConfig) -> Self {
        Self::of_chart(&sim.chart.id, &sim.plane)
    }

    /// The repetition of the latent plane `plane`: each axis's, as the chart's descriptor declares it from the
    /// direction the axis moves.
    pub(super) fn of_plane(plane: &Plane) -> Self {
        let chart = Latent {
            z0: plane.z0,
            q1: plane.q1,
            q2: plane.q2,
        };
        Self::new(chart.descriptor().axes.map(|a| a.repetition()))
    }

    /// Whether no axis repeats: every quad is its own.
    pub fn is_none(&self) -> bool {
        self.axes.iter().all(Repetition::is_none)
    }

    /// The canonical quad of `address` and the texel map onto it. An address already canonical is its own image.
    pub fn image(&self, address: QuadAddress) -> Image {
        let level = address.level;
        let mut cell = [i64::from(address.i), i64::from(address.j)];
        let mut reverse = [false; 2];
        // The pole axes first: crossing one moves the other axis, which its period then folds.
        for (k, axis) in self.axes.iter().enumerate() {
            let Some(pole) = axis.pole else {
                continue;
            };
            let partner = 1 - k;
            let (Some(lo), Some(hi), Some(partner_period)) = (
                cells(pole.poles[0], level),
                cells(pole.poles[1], level),
                self.axes[partner].period.and_then(|p| cells(p, level)),
            ) else {
                continue;
            };
            // The half shift is a whole number of cells, or the crossing is not an image at this level.
            if hi <= lo || partner_period % 2 != 0 {
                continue;
            }
            let (strip, folded) = (hi - lo, (cell[k] - lo).rem_euclid(2 * (hi - lo)));
            if folded >= strip {
                cell[k] = lo + 2 * strip - 1 - folded;
                cell[partner] += partner_period / 2;
                reverse[k] = true;
            } else {
                cell[k] = lo + folded;
            }
        }
        for (c, axis) in cell.iter_mut().zip(&self.axes) {
            if let Some(period) = axis.period.and_then(|p| cells(p, level)) {
                if period > 0 {
                    *c = c.rem_euclid(period);
                }
            }
        }
        Image {
            canonical: QuadAddress {
                level,
                i: i32::try_from(cell[0]).unwrap_or(address.i),
                j: i32::try_from(cell[1]).unwrap_or(address.j),
            },
            reverse,
        }
    }
}

impl Repeats {
    /// The canonical point of the chart point `uv`: the same system's point in the first period of each repeating
    /// axis (`[0, period)`), where a pole crossing reflects the axis back into the first strip and moves the partner by
    /// half its period. A decode takes this point, so every point of one system is decoded once, at one coordinate
    /// (`decode(uv)` and `decode(reduce(uv))` are the same system, the second without the first's rounding at a
    /// large argument).
    ///
    /// Exact when the period is a power of two in the parameter (`floor(u/P)` and `u − P·k` then lose nothing, and two
    /// points one period apart reduce to the same bits); within one rounding of the period otherwise. A point already
    /// in the first period is returned as it is, bit for bit. Don't reduce by `fmod` of a non-dyadic period and call
    /// the images equal: they agree to rounding only.
    pub fn reduce(&self, uv: [f64; 2]) -> [f64; 2] {
        let mut p = uv;
        for (k, axis) in self.axes.iter().enumerate() {
            let (Some(pole), Some(partner)) = (axis.pole, self.axes[1 - k].period) else {
                continue;
            };
            let [lo, hi] = pole.poles;
            let strip = hi - lo;
            if !(strip > 0.0 && strip.is_finite() && partner.is_finite() && partner > 0.0) {
                continue;
            }
            // A point already in the first strip is untouched, bit for bit.
            if (lo..hi).contains(&p[k]) {
                continue;
            }
            let folded = (p[k] - lo).rem_euclid(2.0 * strip);
            if folded >= strip {
                p[k] = lo + 2.0 * strip - folded;
                p[1 - k] += partner / 2.0;
            } else {
                p[k] = lo + folded;
            }
        }
        for (x, axis) in p.iter_mut().zip(&self.axes) {
            if let Some(period) = axis.period.filter(|q| q.is_finite() && *q > 0.0) {
                let mut r = *x - period * (*x / period).floor();
                // `x / period` can round up to an integer for `x` an ulp under it.
                if r < 0.0 {
                    r += period;
                } else if r >= period {
                    r -= period;
                }
                *x = r;
            }
        }
        p
    }
}

impl Image {
    /// The source texel `(x, y)` of the canonical quad for texel `(x, y)` of the image, `n` across.
    pub fn source(&self, x: usize, y: usize, n: usize) -> (usize, usize) {
        (
            if self.reverse[0] { n - 1 - x } else { x },
            if self.reverse[1] { n - 1 - y } else { y },
        )
    }

    /// The image's body from the canonical quad's `body`, `n × n` texels: every sample from its source texel, the
    /// record whole ([`FIELDS`]).
    pub fn apply(&self, body: &Body, n: usize) -> Body {
        let pick = |i: usize| {
            let (x, y) = self.source(i % n, i / n, n);
            y * n + x
        };
        let field = |f: &Field| Field {
            size: f.size,
            outcomes: (0..n * n).map(|i| f.outcomes[pick(i)]).collect(),
        };
        match body {
            Body::Stored(s) => Body::Stored(Stored {
                field: field(&s.field),
                records: (0..n * n).map(|i| s.records[pick(i)]).collect(),
                read: s.read,
                steps: s
                    .steps
                    .as_ref()
                    .map(|t| (0..n * n).map(|i| t[pick(i)]).collect()),
                echo: s.echo.clone(),
            }),
            Body::Outcomes { field: f, why } => Body::Outcomes {
                field: field(f),
                why: why.clone(),
            },
        }
    }
}
