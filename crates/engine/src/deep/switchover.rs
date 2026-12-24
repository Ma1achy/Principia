//! Which quads are placed by a patch, and which of their samples.
//!
//! **The rule.** A sample is taken from its quad's patch only where the patch gives the record the exact decode gives, bit
//! for bit: each stored number is the f64 sum `y = x₀ + J·δ`, the exact decode's is within `e` of it, and the sample is
//! patched where `y − e` and `y + e` narrow to one f32. Narrowing is monotone, so the exact number, between them, narrows
//! there too. Every other sample is decoded. So the two routes meet with no seam, every backend marches the same starts,
//! and a reader that decodes one pixel by itself has the start that was drawn. Don't settle for a patch within an ulp of
//! the decode: each of those then has to be shown, and a stain of the start shows the quads' edges.
//!
//! **The bound `e`**, one a stored number: [`BOUND`] times the patch's largest miss of the exact decode at the quad's
//! corners and edge midpoints, and [`ROUNDING`] f64 ulps of what the decode sums, the slice centre included. A quadratic error that those eight
//! points hold to `M` is at most `1.5·M` anywhere in the quad (`super::morph`); the rest of [`BOUND`] is for the cubic
//! terms.
//!
//! **Why the slice centre counts.** The sums that make a control round by at most `ε·|z₀|`, `ε` an f64 ulp of 1, once in the
//! sample's decode and once in the centre's. Only `β = z_β` still moves the state at a large control: the other links go
//! flat, their slope times `|z₀|` staying of order 1. `β` turns the shape, so a number moves by at most the length of its
//! vector, `√2` of the state's largest number `s`, an angle. Reducing `β` to a circle rounds once more on each side, so the
//! two decodes part by at most `4√2·ε·|z₀|·s`, which is under the [`ROUNDING`]` = 8` allowed.
//!
//! **What it buys** is time: the decode was already taken in f64, so a patch gives no start the exact decode does not.
//! The distance between two neighbours that f32 still tells apart is the start's own ulp, whichever route placed them;
//! where that runs out is [`super::floor`].

use kernel::decode::degenerate::Degenerate;
use kernel::decode::Ic;
use kernel::payload::{ICDescriptor, ICDescriptorOf};
use kernel::slope::Components;
use kernel::stage::decode::DecodeOut;

use super::linearise::{components, linearise, Linearised, Refusal};
use super::morph::outer;
use crate::contract::sim_config::{ChartId, SimConfig};
use crate::field::chart::{Decode, Held};
use crate::quadtree::pow2;
use crate::quadtree::repeat::Repeats;
use crate::quadtree::resolve::nan_max;

/// The level from which a quad of a plane of unit directions is tried for a patch.
pub const SWITCH_LEVEL: i32 = ledger::constants::DEEP_ZOOM_SWITCH_LEVEL.number() as i32;

/// The largest miss at the outer points, times this, bounds a sample's.
pub const BOUND: f64 = ledger::constants::PATCH_BOUND.number();

/// The f64 ulps of the numbers a decode sums that its own rounding is allowed.
pub const ROUNDING: f64 = ledger::constants::PATCH_ROUNDING.number();

/// Where the descriptor's numbers begin: after `(m, r, p)`.
const DESCRIPTOR: usize = size_of::<Components>() / size_of::<f64>();

/// The numbers a start stores: `(m, r, p)`, then the descriptor's, its padding left out.
const STORED: usize = DESCRIPTOR + core::mem::offset_of!(ICDescriptor, _pad) / size_of::<f32>();

/// A start as a march takes it and its record keeps it.
pub type Start = (Ic<f32>, Option<Degenerate>, ICDescriptor);

/// The numbers `out` stores, in f64.
fn stored(out: &DecodeOut<f64>) -> [f64; STORED] {
    let mut x = [0.0; STORED];
    x[..DESCRIPTOR].copy_from_slice(&components(&out.ic));
    let ICDescriptorOf {
        m0,
        m1,
        m2,
        q_mass,
        rho_mag,
        lambda_mag,
        rho_ratio,
        rho_angle,
        K_0,
        V_0,
        virial_ratio,
        r_min_pair_0,
        _pad,
        _tail,
    } = out.descriptor;
    x[DESCRIPTOR..].copy_from_slice(&[
        m0,
        m1,
        m2,
        q_mass,
        rho_mag,
        lambda_mag,
        rho_ratio,
        rho_angle,
        K_0,
        V_0,
        virial_ratio,
        r_min_pair_0,
    ]);
    x
}

/// The start whose stored numbers are `x`.
fn start(x: &[f32; STORED]) -> Start {
    let ic = Ic {
        m: [x[0], x[1], x[2]],
        r: [[x[3], x[4]], [x[5], x[6]], [x[7], x[8]]],
        p: [[x[9], x[10]], [x[11], x[12]], [x[13], x[14]]],
    };
    let d = &x[DESCRIPTOR..];
    let descriptor = ICDescriptor {
        m0: d[0],
        m1: d[1],
        m2: d[2],
        q_mass: d[3],
        rho_mag: d[4],
        lambda_mag: d[5],
        rho_ratio: d[6],
        rho_angle: d[7],
        K_0: d[8],
        V_0: d[9],
        virial_ratio: d[10],
        r_min_pair_0: d[11],
        ..ICDescriptor::default()
    };
    (ic, None, descriptor)
}

/// Whether the quad whose sim key is `sim` is small enough to be tried for a patch. The latent chart's plane is scaled
/// by its directions, so a view of a plane of tiny directions is deep at a coarse address. Read the window, not the
/// address: an anchor moved into the view starts the levels again.
pub fn is_deep(sim: &SimConfig) -> bool {
    let scale = scale(sim);
    (0..2).all(|k| sim.chart.window.half[k] * scale[k] <= pow2(-(SWITCH_LEVEL + 1)))
}

/// How far a unit of `u` and of `v` moves the chart's own coordinates: the latent plane's directions, and 1 on a chart that
/// reads the point itself.
pub(super) fn scale(sim: &SimConfig) -> [f64; 2] {
    let longest = |q: &[f64; 8]| q.iter().fold(0.0, |m, x| nan_max(m, x.abs()));
    match sim.chart.id {
        ChartId::Latent => [longest(&sim.plane.q1), longest(&sim.plane.q2)],
        _ => [1.0; 2],
    }
}

/// A quad's patch with what it can be off by.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Patched {
    x0: [f64; STORED],
    slopes: [[f64; STORED]; 2],
    /// The bound `e` of each stored number.
    pub off: [f64; STORED],
    /// The quad's half-widths.
    pub half: [f64; 2],
}

impl Patched {
    /// The patch of the quad whose sim key is `sim`, or why it has none.
    pub fn of(sim: &SimConfig) -> Result<Self, Refusal> {
        Self::about(sim, &linearise(sim)?)
    }

    /// The patch that places the state by `patch`, whose slopes a control may stretch, bounded by the exact decode.
    pub fn about(sim: &SimConfig, patch: &Linearised) -> Result<Self, Refusal> {
        let held = Held::of(sim).map_err(Refusal::Decode)?;
        let repeats = Repeats::of_sim(sim);
        let centre = sim.chart.window.centre;
        let mut probes = [([0.0; 2], [0.0; STORED]); 8];
        for (probe, s) in probes.iter_mut().zip(outer()) {
            let at = [0, 1].map(|k| centre[k] + s[k] * patch.half[k]);
            let out = held
                .decode(repeats.reduce(at), sim)
                .map_err(Refusal::Decode)?;
            if let Some(d) = out.degenerate {
                return Err(Refusal::Degenerate(d));
            }
            *probe = ([0, 1].map(|k| at[k] - centre[k]), stored(&out));
        }
        let x0 = stored(&patch.centre);
        // The state's slopes are exact; the descriptor's are the differences across the quad, as a morph's are.
        let slopes = [0, 1].map(|axis| {
            let [(d1, x1), (d0, x0)] = [&probes[2 * axis], &probes[2 * axis + 1]];
            core::array::from_fn(|k| {
                if k < DESCRIPTOR {
                    patch.slopes[axis][k]
                } else {
                    (x1[k] - x0[k]) / (d1[axis] - d0[axis])
                }
            })
        });
        let mut this = Self {
            x0,
            slopes,
            off: [0.0; STORED],
            half: patch.half,
        };
        // The latent decode sums each control as `z₀ + (2u − 1)·q₁ + (2v − 1)·q₂`, which rounds at the size of `z₀`. Don't
        // leave that to the outer points: they are at dyadic offsets, whose sums can be exact where a sample's round.
        let far = match sim.chart.id {
            ChartId::Latent => sim.plane.z0.iter().fold(1.0, |m, z| nan_max(m, z.abs())),
            _ => 1.0,
        };
        let summed = summed(&x0).map(|s| s * far);
        for k in 0..STORED {
            // A number the chart does not move is a constant of the decode, a zero or `cos(π/2)`, and carries only its own
            // rounding: the state's would be wider than it is.
            let still = slopes.iter().all(|s| s[k] == 0.0)
                && probes
                    .iter()
                    .all(|(_, x)| x[k].to_bits() == x0[k].to_bits());
            if still {
                this.off[k] = ROUNDING * f64::EPSILON * x0[k].abs();
                continue;
            }
            let miss = probes.iter().fold(0.0, |m, (d, x)| {
                nan_max(m, (this.number(k, *d) - x[k]).abs())
            });
            // The sample's chart point is rounded too, and the slope carries that into the decode. A chart that adds the
            // point to an offset rounds at the offset, however near 0 the point is.
            let moved: f64 = (0..2)
                .map(|a| (slopes[a][k] * nan_max(1.0, centre[a].abs())).abs())
                .sum();
            this.off[k] = BOUND * miss + ROUNDING * f64::EPSILON * (summed[k] + moved);
        }
        let all = this.off.iter().chain(&x0).chain(slopes.iter().flatten());
        // Don't let a NaN bound through: `y ± NaN` narrow to one NaN, which would read as agreement.
        if !all.copied().all(f64::is_finite) {
            return Err(Refusal::NotFinite);
        }
        Ok(this)
    }

    /// The centre's stored numbers.
    pub fn x0(&self) -> &[f64; STORED] {
        &self.x0
    }

    /// Stored number `k` at offset `d` from the centre, in f64.
    fn number(&self, k: usize, d: [f64; 2]) -> f64 {
        let moved = self.slopes[0][k] * d[0] + self.slopes[1][k] * d[1];
        // `-0 + 0` is `+0`: a number nothing moves keeps its bits.
        if moved == 0.0 {
            self.x0[k]
        } else {
            self.x0[k] + moved
        }
    }

    /// Whether a number placed at offset `d` is further than its bound from `exact`, the decode there. No start need be
    /// wrong for that: few samples lie near enough an f32 rounding edge to show it.
    pub fn past(&self, d: [f64; 2], exact: &DecodeOut<f64>) -> bool {
        let x = stored(exact);
        // A NaN is past every bound.
        !(0..STORED).all(|k| (self.number(k, d) - x[k]).abs() <= self.off[k])
    }

    /// The start at offset `d` from the centre where it is the exact decode's bit for bit; `None` where that is not
    /// known, and the sample is decoded.
    pub fn at(&self, d: [f64; 2]) -> Option<Start> {
        let mut x = [0.0f32; STORED];
        for (k, x) in x.iter_mut().enumerate() {
            let (y, e) = (self.number(k, d), self.off[k]);
            *x = y as f32;
            // A zero with no bound about it is itself, whatever its sign: `-0 + 0` is `+0`.
            let same = |a: f64| e == 0.0 || (a as f32).to_bits() == x.to_bits();
            if !(same(y - e) && same(y + e)) {
                return None;
            }
        }
        Some(start(&x))
    }
}

/// The size of what each stored number is summed from, whose f64 rounding it carries: the state's largest number, and for
/// the descriptor its own value times how much nearer two of the lengths it divides by are than the state is wide.
fn summed(x: &[f64; STORED]) -> [f64; STORED] {
    let largest = |r: core::ops::Range<usize>| x[r].iter().fold(0.0, |m, x| nan_max(m, x.abs()));
    let state = largest(0..DESCRIPTOR);
    let d = &x[DESCRIPTOR..];
    let nearest = -nan_max(nan_max(-d[4], -d[5]), -d[11]);
    let near = 1.0 + largest(3..9) / nearest;
    core::array::from_fn(|k| match k {
        0..DESCRIPTOR => state,
        // An angle's rounding is a turn's, however small the angle.
        22 => core::f64::consts::PI * near,
        _ => x[k].abs() * near,
    })
}
