//! The quadtree: the slice plane's frame cut into quads, each one square computed as `N × N` texels.
//!
//! **The frame.** A slice plane is the affine map `z(u, v) = z₀ + (2u − 1)·q₁ + (2v − 1)·q₂` of the anchor `(z₀, q₁,
//! q₂)` the quad was addressed against (`Plane`); `(u, v)` are the plane's own coordinates, `v` up. A [`QuadAddress`]
//! `(level, i, j)` names the square of side `2^-level` at column `i` and row `j` of that frame, so the root is the
//! anchor's own `[0, 1]²` and an address never depends on where the view is, how many texels the quad has or how
//! large the screen is.
//!
//! **The texels.** A quad's texel `(x, y)`, `y` up from the bottom row, is one simulation, at the centre of its cell:
//! quad UV `((x + ½)/N, (y + ½)/N)`, plane point [`Quad::sample`]. That is the point `first_slice::Quad::at`
//! decodes, so the quad's samples are the engine's samples: [`Quad::sim`] is the anchor's sim key with the quad's
//! rectangle as the chart's window, and a quad job is keyed on it. `N` changes how finely the same rectangle is
//! sampled, never which rectangle.
//!
//! **The view.** The figure shows the plane of the sim key as it stands, `(s, t) ∈ [0, 1]²` over its rect. A pan or a
//! zoom of it is an affine map of the anchor's plane coordinates ([`ViewMap`]); a tilt or any other edit is not one,
//! and the caller anchors a new quad there. Don't key the quad on the view: a pan then re-integrates a quad whose
//! samples did not change.
//!
//! The mappings, each an invertible pair: figure/view `(s, t)` ↔ plane `(u, v)` ([`ViewMap`]); plane ↔ quad UV
//! ([`Quad::plane_to_uv`], [`Quad::uv_to_plane`]); quad UV ↔ texel ([`Quad::uv_to_texel`], [`Quad::texel_uv`]). The
//! screen's pixel ↔ view pair is the front end's, with its placement.

use crate::contract::sim_config::{Plane, SimConfig, Window};

pub mod adaptive;
pub mod cache;
pub mod device;
pub mod domain;
pub mod draw;
pub mod frontier;
mod generated;
pub mod gpu;
pub mod grid;
pub mod keep;
pub mod march;
pub mod meta;
pub mod motion;
pub mod pins;
pub mod planner;
pub mod repeat;
pub mod resolve;
pub mod sea;
pub mod state;

pub use generated::*;
pub use meta::QuadMeta;

/// A quad's address in the slice plane's frame: `i` columns right and `j` rows up of the origin at `level`, whose
/// cells have side `2^-level` of the root's. The lattice of a level goes on past the root, so `i` and `j` are signed:
/// a view panned off the root needs the cells beside it. The level is signed too: a level below 0 has cells `2^-level`
/// roots across, so a view zoomed out past the root is covered by coarser cells, never by more and more roots. The
/// quadtree's own cells inside the root are the ones [`QuadAddress::is_valid`] accepts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct QuadAddress {
    /// The depth: 0 is the root, the anchor's own square; below 0 the cells are coarser than it.
    pub level: i32,
    /// The column; `0 ≤ i < 2^level` within the root.
    pub i: i32,
    /// The row, up from the bottom; `0 ≤ j < 2^level` within the root.
    pub j: i32,
}

impl QuadAddress {
    /// The root: the anchor plane's whole square.
    pub fn root() -> Self {
        Self {
            level: 0,
            i: 0,
            j: 0,
        }
    }

    /// Whether the address names a cell inside the root square: a level of at least 0.
    pub fn is_valid(&self) -> bool {
        let inside = |c: i32| (0..1i64 << self.level.max(0)).contains(&i64::from(c));
        self.is_cell() && self.level >= 0 && inside(self.i) && inside(self.j)
    }

    /// Whether the address names a cell of its level's lattice, in the root or beside it: the level is within
    /// [`QuadAddress::deepest`] of 0, so that a column and a row at it are `i32`s and its side an exact power of two.
    pub fn is_cell(&self) -> bool {
        self.level.abs() <= Self::deepest()
    }

    /// The finest level, and the negative of the coarsest.
    pub fn deepest() -> i32 {
        i32::BITS as i32 - 2
    }

    /// The cell one level coarser that holds this one, `None` at the coarsest level. The shift floors, so a negative
    /// column goes to the cell it is in, not the one toward zero.
    pub fn parent(&self) -> Option<Self> {
        (self.is_cell() && self.level > -Self::deepest()).then(|| Self {
            level: self.level - 1,
            i: self.i >> 1,
            j: self.j >> 1,
        })
    }

    /// The cell at `level`, at most this one's, that holds this one; `None` past the coarsest level.
    pub fn parent_at(&self, level: i32) -> Option<Self> {
        let mut a = *self;
        while a.level > level {
            a = a.parent()?;
        }
        (a.level == level).then_some(a)
    }

    /// The four cells one level finer that tile this one, bottom row first, `y` up; `None` at the finest level or where
    /// a column or row would pass `i32`.
    pub fn children(&self) -> Option<[Self; 4]> {
        if !self.is_cell() || self.level >= Self::deepest() {
            return None;
        }
        let at = |c: i32, k: i32| c.checked_mul(2)?.checked_add(k);
        let child = |dx: i32, dy: i32| -> Option<Self> {
            Some(Self {
                level: self.level + 1,
                i: at(self.i, dx)?,
                j: at(self.j, dy)?,
            })
        };
        Some([child(0, 0)?, child(1, 0)?, child(0, 1)?, child(1, 1)?])
    }

    /// The cell at `level` that holds this one, `None` where `level` is finer than the address's or out of range.
    pub fn ancestor_at(&self, level: i32) -> Option<Self> {
        let up = i64::from(self.level) - i64::from(level);
        let shifted = |c: i32| (i64::from(c) >> up.min(62)) as i32;
        (self.is_cell() && up >= 0 && level.abs() <= Self::deepest()).then(|| Self {
            level,
            i: shifted(self.i),
            j: shifted(self.j),
        })
    }

    /// The quad's window on the anchor plane's coordinates: the root's [`Window::SQUARE`], narrowed to the cell. The
    /// cell's half-width is the root's over `2^level` (exact: a power of two) and its centre is the root's lower edge
    /// plus `2i + 1` of those halves.
    ///
    /// # Panics
    ///
    /// Where the address is not a [cell](QuadAddress::is_cell) of its level.
    pub fn window(&self) -> Window {
        assert!(self.is_cell(), "the quad address {self:?} names no cell");
        let root = Window::SQUARE;
        let half = root.half.map(|h| h * pow2(-self.level));
        let at =
            |k: usize, n: i32| root.centre[k] - root.half[k] + (2.0 * f64::from(n) + 1.0) * half[k];
        Window {
            centre: [at(0, self.i), at(1, self.j)],
            half,
        }
    }

    /// The quad's rectangle in plane coordinates, `[u₀, v₀, u₁, v₁]`.
    pub fn rect(&self) -> [f64; 4] {
        let w = self.window();
        [
            w.centre[0] - w.half[0],
            w.centre[1] - w.half[1],
            w.centre[0] + w.half[0],
            w.centre[1] + w.half[1],
        ]
    }
}

/// `2^k` exactly for `|k|` under 1000: built from the exponent bits, never a power function, so it is the same on every
/// platform.
pub fn pow2(k: i32) -> f64 {
    f64::from_bits(((1023 + i64::from(k)) as u64) << 52)
}

/// The size band the level choice keeps a quad in on screen, in points: at least `lo` and under `hi` across. The band is
/// at least an octave wide, so a zoom that makes a level go finer has to come back by the band's slack before it goes
/// coarser again: a level does not flap under a jittering zoom.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QuadBand {
    /// The smallest a quad is allowed on screen before the level goes coarser.
    pub lo: f64,
    /// The size at which the level goes finer.
    pub hi: f64,
}

impl QuadBand {
    /// The band `[lo, hi)`; `None` unless `0 < lo` and `hi ≥ 2·lo`: a band under an octave wide has no level whose quad
    /// stays inside it.
    pub fn new(lo: f64, hi: f64) -> Option<Self> {
        (lo > 0.0 && hi >= 2.0 * lo && hi.is_finite()).then_some(Self { lo, hi })
    }
}

/// The level whose quads are the size the screen wants, when the root is `root_px` points across: the one from `previous`
/// (0 where there is none) moved finer while its quad is at least `band.hi` and coarser while it is under `band.lo`, so
/// the quad ends in the band and a level already in it stays. A root with no size (zero, negative, not a number) keeps
/// `previous`. Compares against exact powers of two; no logarithm.
pub fn level_for(root_px: f64, band: QuadBand, previous: Option<i32>) -> i32 {
    let deepest = QuadAddress::deepest();
    let mut level = previous.unwrap_or(0).clamp(-deepest, deepest);
    if !(root_px.is_finite() && root_px > 0.0) {
        return level;
    }
    let quad = |l: i32| root_px * pow2(-l);
    while level < deepest && quad(level) >= band.hi {
        level += 1;
    }
    while level > -deepest && quad(level) < band.lo {
        level -= 1;
    }
    level
}

impl std::fmt::Display for QuadAddress {
    /// `level/i/j`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}/{}/{}", self.level, self.i, self.j)
    }
}

/// Whether the chart's own window is the rectangle of its coordinates the view shows: the free-fall plane's `(ξ, η)`
/// window, the side-ratio plane's rectangle of ratios and the Šuvakov plane's `(p₁, p₂)` rectangle, which the chart
/// (itself the identity there) cannot supply. On the other charts the anchor's window is the unit square and the quad's
/// replaces it, so it is not part of what a quad computes.
pub fn holds_window(id: &crate::contract::sim_config::ChartId) -> bool {
    use crate::contract::sim_config::ChartId;
    matches!(
        id,
        ChartId::ThirdBody { .. } | ChartId::SideRatio { .. } | ChartId::SuvakovPlane { .. }
    )
}

/// The landing a quad's records stand at for the playhead `t` under `sim`: the latest landing at or before `t` on the
/// sim key's `Δ_sync` ([`crate::time_coordinate::index_at_or_before`]), the boundary Time's readout names; `None` at or
/// past the horizon `T` (its records, whatever landing `T` rounds to), and where the sim key has no grid, whose quads
/// are refused at every landing. A time before 0 is landing 0. Don't floor on the march's f32 `Δ_sync` widened: on a
/// `Δ_sync` with no exact f32 value (0.1) a playhead on a boundary would draw the landing before the one the readout
/// names.
pub fn playhead_landing(sim: &SimConfig, t: f64) -> Option<u32> {
    // At or past `T` the playhead is at the horizon, before any flooring: the top is `T` rounded up to a stored tick,
    // so a `T` just short of a landing floors to the landing before it, not to the horizon's records.
    if t >= sim.horizon.t {
        return None;
    }
    floored_landing(sim, t)
}

/// The latest landing at or before `t` short of the grid's top, the horizon's end not looked at: [`playhead_landing`]
/// reads that first.
pub(crate) fn floored_landing(sim: &SimConfig, t: f64) -> Option<u32> {
    use crate::time_coordinate::{index_at_or_before, TimeRefused};
    let key = crate::first_slice::uniforms_for(sim).ok()?;
    let grid = crate::field::record::Grid::of(&key);
    let k = match index_at_or_before(sim.horizon.delta_sync, t) {
        Ok(k) => k,
        Err(TimeRefused::BeforeStart { .. }) => 0,
        Err(_) => return None,
    };
    (k < u64::from(grid.steps())).then_some(k as u32)
}

/// The sim key a sample of the picture decodes under where the window `shown` of the anchor's plane is what is sampled:
/// [`Quad::sim`]'s, for any rectangle of the plane.
pub(crate) fn shown_key(anchor: &SimConfig, shown: Window) -> SimConfig {
    let mut sim = anchor.keyed();
    sim.chart.window = if holds_window(&anchor.chart.id) {
        within(&anchor.chart.window, &shown)
    } else {
        shown
    };
    sim
}

/// The cell `cell`, a window on the unit square, read inside `outer`: `outer`'s centre and half-width at the cell's
/// corners. The root cell (centre and half `½`) maps to `outer` bit for bit.
pub(crate) fn within(outer: &Window, cell: &Window) -> Window {
    Window {
        centre: [0, 1].map(|k| outer.centre[k] + outer.half[k] * (2.0 * cell.centre[k] - 1.0)),
        half: [0, 1].map(|k| outer.half[k] * (2.0 * cell.half[k])),
    }
}

/// One quad at a texel resolution: `n × n` simulations over the quad's rectangle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Quad {
    /// Which square of the anchor plane.
    pub address: QuadAddress,
    /// The texels across and up: independent of the screen's pixels.
    pub n: usize,
}

impl Quad {
    /// The root quad at `n × n` texels.
    pub fn root(n: usize) -> Self {
        Self {
            address: QuadAddress::root(),
            n,
        }
    }

    /// The samples across and up, `[n, n]`: the size a quad job marches at.
    pub fn size(&self) -> [usize; 2] {
        [self.n; 2]
    }

    /// The sim key the quad computes under: `anchor`'s [`SimConfig::keyed`] with the quad's rectangle as the chart's
    /// window, so the CPU backend's sample `(x, y)` is [`Quad::sample`]. Everything else of the key, the plane
    /// included, is the anchor's. Don't clone the anchor whole: it carries `tau`, which no march reads, and a key built
    /// on it (the hover's) would march again on a `tau` edit.
    pub fn sim(&self, anchor: &SimConfig) -> SimConfig {
        shown_key(anchor, self.address.window())
    }

    /// The quad's rectangle in plane coordinates, `[u₀, v₀, u₁, v₁]`; the same whatever `n` is.
    pub fn rect(&self) -> [f64; 4] {
        self.address.rect()
    }

    /// The quad UV `(0..1)²` of the plane point `p`, `v` up.
    pub fn plane_to_uv(&self, p: [f64; 2]) -> [f64; 2] {
        let w = self.address.window();
        [0, 1].map(|k| ((p[k] - w.centre[k]) / w.half[k] + 1.0) / 2.0)
    }

    /// The plane point of the quad UV `uv`.
    pub fn uv_to_plane(&self, uv: [f64; 2]) -> [f64; 2] {
        self.address.window().at(uv[0], uv[1])
    }

    /// The quad UV of the centre of texel `(x, y)`.
    pub fn texel_uv(&self, x: usize, y: usize) -> [f64; 2] {
        [x, y].map(|k| (k as f64 + 0.5) / self.n as f64)
    }

    /// The texel holding the quad UV `uv`: cells are half open, so UV 1 on an edge belongs to the neighbour. `None`
    /// past the quad.
    pub fn uv_to_texel(&self, uv: [f64; 2]) -> Option<[usize; 2]> {
        let n = self.n as f64;
        let [x, y] = uv.map(|c| (c * n).floor());
        let inside = |c: f64| (0.0..n).contains(&c);
        (inside(x) && inside(y)).then_some([x as usize, y as usize])
    }

    /// The plane point texel `(x, y)` simulates: the point `first_slice::Quad::at` decodes.
    pub fn sample(&self, x: usize, y: usize) -> [f64; 2] {
        self.uv_to_plane(self.texel_uv(x, y))
    }

    /// The texel holding the plane point `p`, `None` past the quad.
    pub fn texel_at(&self, p: [f64; 2]) -> Option<[usize; 2]> {
        self.uv_to_texel(self.plane_to_uv(p))
    }
}

/// The affine map from the view's `(s, t) ∈ [0, 1]²` to an anchor's plane coordinates, for a view that is a pan and a
/// zoom of the anchor: `(u, v) = origin + scale ∘ (s, t)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewMap {
    /// The plane point of the view's `(0, 0)`.
    pub origin: [f64; 2],
    /// Plane units per view unit, per axis; a zoom in is below 1.
    pub scale: [f64; 2],
}

impl ViewMap {
    /// The view of `view` on the plane of `anchor`; `None` where it is more than a pan and a zoom of it (a tilt, a
    /// rotation, a slice moved off the anchor's plane, or an anchor with no area).
    pub fn between(anchor: &Plane, view: &Plane) -> Option<Self> {
        let dot = |a: &[f64; 8], b: &[f64; 8]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
        let sub =
            |a: &[f64; 8], b: &[f64; 8]| -> [f64; 8] { core::array::from_fn(|k| a[k] - b[k]) };
        let norm = |a: &[f64; 8]| dot(a, a).sqrt();
        let (g11, g12, g22) = (
            dot(&anchor.q1, &anchor.q1),
            dot(&anchor.q1, &anchor.q2),
            dot(&anchor.q2, &anchor.q2),
        );
        let det = g11 * g22 - g12 * g12;
        // Relative tolerance of a map computed at f64 from two planes edited by f64 arithmetic.
        let tol = 1e-9;
        // A NaN anchor fails the comparison too.
        if det.is_nan() || det <= tol * g11 * g22 {
            return None;
        }
        // The view's own size, and the rounding of a centre moved there by many small pans, in the centres' size. Don't
        // allow for the anchor's size: a view zoomed far in is smaller than that allowance, so a tilt or a slice of it
        // would pass for a pan and be drawn from the anchor's quads.
        let size = norm(&view.q1) + norm(&view.q2);
        let rounding = pow2(-44) * (norm(&anchor.z0) + norm(&view.z0));
        // `w` in the anchor's basis, `None` where it leaves the anchor's span by more than `slack`.
        let coords = |w: &[f64; 8], slack: f64| -> Option<[f64; 2]> {
            let (b1, b2) = (dot(&anchor.q1, w), dot(&anchor.q2, w));
            let c = [(g22 * b1 - g12 * b2) / det, (g11 * b2 - g12 * b1) / det];
            let rest: [f64; 8] =
                core::array::from_fn(|k| w[k] - c[0] * anchor.q1[k] - c[1] * anchor.q2[k]);
            (norm(&rest) <= slack).then_some(c)
        };
        let d = coords(&sub(&view.z0, &anchor.z0), tol * size + rounding)?;
        let a1 = coords(&view.q1, tol * norm(&view.q1))?;
        let a2 = coords(&view.q2, tol * norm(&view.q2))?;
        // A pan and a zoom keep each view axis along its anchor axis.
        let off = a1[1].abs().max(a2[0].abs());
        let diag = a1[0].abs().max(a2[1].abs());
        if a1[0] <= 0.0 || a2[1] <= 0.0 || off > tol * diag {
            return None;
        }
        Some(Self {
            origin: [(1.0 + d[0] - a1[0]) / 2.0, (1.0 + d[1] - a2[1]) / 2.0],
            scale: [a1[0], a2[1]],
        })
    }

    /// The identity: the view is the anchor's plane.
    pub fn identity() -> Self {
        Self {
            origin: [0.0, 0.0],
            scale: [1.0, 1.0],
        }
    }

    /// The plane point of the view point `st`.
    pub fn view_to_plane(&self, st: [f64; 2]) -> [f64; 2] {
        [0, 1].map(|k| self.origin[k] + self.scale[k] * st[k])
    }

    /// The view point of the plane point `p`.
    pub fn plane_to_view(&self, p: [f64; 2]) -> [f64; 2] {
        [0, 1].map(|k| (p[k] - self.origin[k]) / self.scale[k])
    }

    /// The rectangle `[s₀, t₀, s₁, t₁]` in view coordinates that the plane rectangle `rect` occupies: where a quad is on
    /// the figure.
    pub fn rect_in_view(&self, rect: [f64; 4]) -> [f64; 4] {
        let a = self.plane_to_view([rect[0], rect[1]]);
        let b = self.plane_to_view([rect[2], rect[3]]);
        [
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[0].max(b[0]),
            a[1].max(b[1]),
        ]
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_keep;
#[cfg(test)]
mod tests_landing;
