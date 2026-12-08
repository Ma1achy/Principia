//! The tile: one quad of the slice plane's frame, computed as `N × N` texels.
//!
//! **The frame.** A slice plane is the affine map `z(u, v) = z₀ + (2u − 1)·q₁ + (2v − 1)·q₂` of the anchor `(z₀, q₁,
//! q₂)` the tile was addressed against (`Plane`); `(u, v)` are the plane's own coordinates, `v` up. A [`QuadAddress`]
//! `(level, i, j)` names the square of side `2^-level` at column `i` and row `j` of that frame, so the root is the
//! anchor's own `[0, 1]²` and an address never depends on where the view is, how many texels the tile has or how
//! large the screen is.
//!
//! **The texels.** A tile's texel `(x, y)`, `y` up from the bottom row, is one simulation, at the centre of its cell:
//! quad UV `((x + ½)/N, (y + ½)/N)`, plane point [`Tile::sample`]. That is the point `first_slice::Quad::at`
//! decodes, so the tile's samples are the engine's samples: [`Tile::sim`] is the anchor's sim key with the quad's
//! rectangle as the chart's window, and the field service keys on it. `N` changes how finely the same rectangle is
//! sampled, never which rectangle.
//!
//! **The view.** The figure shows the plane of the sim key as it stands, `(s, t) ∈ [0, 1]²` over its rect. A pan or a
//! zoom of it is an affine map of the anchor's plane coordinates ([`ViewMap`]); a tilt or any other edit is not one,
//! and the caller anchors a new tile there. Don't key the tile on the view: a pan then re-integrates a tile whose
//! samples did not change.
//!
//! The mappings, each an invertible pair: figure/view `(s, t)` ↔ plane `(u, v)` ([`ViewMap`]); plane ↔ quad UV
//! ([`Tile::plane_to_uv`], [`Tile::uv_to_plane`]); quad UV ↔ texel ([`Tile::uv_to_texel`], [`Tile::texel_uv`]). The
//! screen's pixel ↔ view pair is the front end's, with its placement.

use crate::contract::sim_config::{Plane, SimConfig, Window};

pub mod cache;
pub mod grid;

/// A quad's address in the slice plane's frame: `i` columns right and `j` rows up of the origin at `level`, whose
/// cells have side `2^-level` of the root's. The lattice of a level goes on past the root, so `i` and `j` are signed:
/// a view panned off the root needs the cells beside it. The quadtree's own cells are the ones [`QuadAddress::is_valid`]
/// accepts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct QuadAddress {
    /// The depth: 0 is the root, the anchor's own square.
    pub level: u32,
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

    /// Whether the address names a cell of the root: a level is at most 30, so that a column and a row are `i32`s.
    pub fn is_valid(&self) -> bool {
        let inside = |c: i32| (0..1i64 << self.level).contains(&i64::from(c));
        self.is_cell() && inside(self.i) && inside(self.j)
    }

    /// Whether the address names a cell of its level's lattice, in the root or beside it.
    pub fn is_cell(&self) -> bool {
        self.level < i32::BITS - 1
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
        let cells = (1u64 << self.level) as f64;
        let half = root.half.map(|h| h / cells);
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

impl std::fmt::Display for QuadAddress {
    /// `level/i/j`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}/{}/{}", self.level, self.i, self.j)
    }
}

/// One quad at a texel resolution: `n × n` simulations over the quad's rectangle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Tile {
    /// Which square of the anchor plane.
    pub address: QuadAddress,
    /// The texels across and up: independent of the screen's pixels.
    pub n: usize,
}

impl Tile {
    /// The root quad at `n × n` texels.
    pub fn root(n: usize) -> Self {
        Self {
            address: QuadAddress::root(),
            n,
        }
    }

    /// The samples across and up, `[n, n]`: the field service's size.
    pub fn size(&self) -> [usize; 2] {
        [self.n; 2]
    }

    /// The sim key the tile computes under: `anchor` with the quad's rectangle as the chart's window, so the CPU
    /// backend's sample `(x, y)` is [`Tile::sample`]. Everything else of the key, the plane included, is the anchor's.
    pub fn sim(&self, anchor: &SimConfig) -> SimConfig {
        let mut sim = anchor.clone();
        sim.chart.window = self.address.window();
        sim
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
        let scale = norm(&anchor.q1) + norm(&anchor.q2);
        // `w` in the anchor's basis, `None` where it leaves the anchor's span.
        let coords = |w: &[f64; 8]| -> Option<[f64; 2]> {
            let (b1, b2) = (dot(&anchor.q1, w), dot(&anchor.q2, w));
            let c = [(g22 * b1 - g12 * b2) / det, (g11 * b2 - g12 * b1) / det];
            let rest: [f64; 8] =
                core::array::from_fn(|k| w[k] - c[0] * anchor.q1[k] - c[1] * anchor.q2[k]);
            (norm(&rest) <= tol * (norm(w) + scale)).then_some(c)
        };
        let d = coords(&sub(&view.z0, &anchor.z0))?;
        let a1 = coords(&view.q1)?;
        let a2 = coords(&view.q2)?;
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

    /// The rectangle `[s₀, t₀, s₁, t₁]` in view coordinates that the plane rectangle `rect` occupies: where a tile is on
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
