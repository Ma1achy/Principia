//! Chart position's colour slot (state map SM6, SM11; colour composition §1.5): a base, then an ordered list of layers,
//! over a point on the target chart's quotient, and the two brightness occupants beside it. This is the map in f64,
//! unclamped: what the shader's colour node transcribes, what the legend samples over the target chart, and what the
//! one-to-one, gamut and seam measurements read.
//!
//! **The point** ([`Point`]). The sphere's signed `n̂`; a flat chart's point in chart units with the frame's compacted
//! `s` beside it (`±∞` in chart units on an axis that left, `s = ±1` there); the cylinder's `θ` on its lift and its
//! line coordinate in chart units; the simplex's masses.
//!
//! **Tile coordinates** ([`tile_xy`]). On the sphere `X = (θ mod 2π)/2π·n_θ`, `Y = φ/π·n_θ/2` with `φ` the colatitude
//! from `n̂₃ = +1` and `n_θ = 6·max(1, round(n/6))`; on the simplex `X = n(m₂ + m₃/2)`, `Y = n·m₃·√3/2`; on a flat chart
//! in chart units `X = (u − x_min)/(x_max − x_min)·n_x`, `Y = (v − y_min)/(y_max − y_min)·n_y`, `n_x = n` (`n_θ` on the
//! cylinder), `n_y = max(1, round(n_x·H/W))`, a left axis taking the home rectangle's edge on its side; in the squashed
//! square `X = (sₓ + 1)/2·n`. The cylinder's `X` is on `θ`'s lift, never wrapped: every pattern closes across the seam
//! because `n_θ` is a multiple of 6, so the index swatches (mod 3) and the parities (mod 2) repeat exactly each turn.
//! `round` is half up, as the prototype's `Math.round`.
//!
//! **What owns lightness.** Only the 2D and 3D gradients must be one-to-one (SM6): the sphere's 3D map, the plane's
//! linear `(a, b) = C·(sₓ, s_y)` at one `L`, the cylinder's, the simplex's, and the Torus within one period. Site
//! blends, palettes and layers are classifications, many-to-one by design. [`spends_l`] names the bases after which a
//! brightness no longer leaves the picture one-to-one.

use std::f64::consts::{PI, TAU};

use ledger::constants as k;

use crate::colour::site_blend::{self, Kernel, Space};
use crate::colour::space::{linear_to_oklab, oklab_to_linear, srgb_to_oklab};
use crate::colour::swatch::Swatch;

/// An OKLab colour `(L, a, b)`.
pub type Lab = [f64; 3];

/// The quotient a point lies on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Quotient {
    Sphere,
    Plane,
    Cylinder,
    Simplex,
}

impl Quotient {
    pub const ALL: [Quotient; 4] = [
        Quotient::Sphere,
        Quotient::Plane,
        Quotient::Cylinder,
        Quotient::Simplex,
    ];

    /// The quotient's diameter in the embedding [`embed`] gives it (SM11's Displacement): the sphere 2, the cylinder
    /// `2√2`, the simplex `√2`, the plane `2√2`.
    pub fn diameter(self) -> f64 {
        match self {
            Quotient::Sphere => 2.0,
            Quotient::Plane | Quotient::Cylinder => 2.0 * std::f64::consts::SQRT_2,
            Quotient::Simplex => std::f64::consts::SQRT_2,
        }
    }
}

/// A point on a quotient as the slot reads it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Point {
    /// The shape sphere's signed `n̂`.
    Sphere([f64; 3]),
    /// A flat chart: `u` in chart units, `±∞` on an axis that left, and the frame's compacted `s`, `±1` there.
    Plane { u: [f64; 2], s: [f64; 2] },
    /// The cylinder: `θ` on its lift, radians, and `v`, the line's coordinate in chart units.
    Cylinder { theta: f64, v: f64 },
    /// The mass simplex: the masses `(m₁, m₂, m₃)`, summing to 1.
    Simplex([f64; 3]),
}

impl Point {
    pub fn quotient(&self) -> Quotient {
        match self {
            Point::Sphere(_) => Quotient::Sphere,
            Point::Plane { .. } => Quotient::Plane,
            Point::Cylinder { .. } => Quotient::Cylinder,
            Point::Simplex(_) => Quotient::Simplex,
        }
    }

    /// A flat chart's point in the chart frame: `s = tanh(2u − 1)` on each axis, the edge `±1` where it is `±∞`.
    pub fn chart(u: [f64; 2]) -> Point {
        Point::Plane {
            u,
            s: u.map(|x| libm::tanh(2.0 * x - 1.0)),
        }
    }

    /// The mass simplex chart's `(u, v)` as masses: the chart's shear `m₂ = u`, `m₃ = (1 − u)·v`,
    /// `m₁ = (1 − u)·(1 − v)`, without the chart's interior buffer.
    pub fn simplex_uv(u: [f64; 2]) -> Point {
        let x = u[0];
        let y = (1.0 - u[0]) * u[1];
        Point::Simplex([(1.0 - u[0]) - y, x, y])
    }
}

/// The target chart's home rectangle in chart units and its aspect on screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geometry {
    /// `[x_min, x_max]`; on the cylinder `θ`'s turn is fixed and this is unread.
    pub x: [f64; 2],
    /// `[y_min, y_max]`.
    pub y: [f64; 2],
    /// `H/W`, the rectangle's height over its width on screen.
    pub aspect: f64,
}

impl Default for Geometry {
    /// The app's charts: the home square `[0, 1]²`, square on screen.
    fn default() -> Self {
        Geometry {
            x: [0.0, 1.0],
            y: [0.0, 1.0],
            aspect: 1.0,
        }
    }
}

// ── The calibrations (the constants register's chart-slot entries, proposed with the prototype's values) ──────────

fn c(b: k::ConstantBuilder) -> f64 {
    b.number()
}

/// The 3D, 2D and simplex maps (SM6's table), OKLab.
pub fn position_lab(p: &Point) -> Lab {
    match *p {
        Point::Sphere([n1, n2, n3]) => [
            c(k::CHART_SLOT_SPHERE_L0) + c(k::CHART_SLOT_SPHERE_L_SLOPE) * n3,
            c(k::CHART_SLOT_SPHERE_C) * n1,
            c(k::CHART_SLOT_SPHERE_C) * n2,
        ],
        Point::Plane { s, .. } => [
            c(k::CHART_SLOT_PLANE_L),
            c(k::CHART_SLOT_PLANE_C) * s[0],
            c(k::CHART_SLOT_PLANE_C) * s[1],
        ],
        Point::Cylinder { theta, v } => [
            c(k::CHART_SLOT_CYLINDER_L0)
                + c(k::CHART_SLOT_CYLINDER_L_SLOPE)
                    * libm::tanh(v / c(k::CHART_SLOT_CYLINDER_KAPPA)),
            c(k::CHART_SLOT_CYLINDER_C) * libm::cos(theta),
            c(k::CHART_SLOT_CYLINDER_C) * libm::sin(theta),
        ],
        Point::Simplex(m) => {
            let (mut a, mut b) = (0.0, 0.0);
            for (i, mi) in m.iter().enumerate() {
                let h = TAU * i as f64 / 3.0 + 0.5;
                a += mi * libm::cos(h);
                b += mi * libm::sin(h);
            }
            let cc = c(k::CHART_SLOT_SIMPLEX_C);
            [c(k::CHART_SLOT_SIMPLEX_L), cc * a, cc * b]
        }
    }
}

/// The 1D ramp's three stops, sRGB 8-bit, taken to OKLab and interpolated there: indigo, teal, yellow.
pub const RAMP_SRGB8: [[u8; 3]; 3] = [[59, 47, 128], [33, 144, 141], [253, 231, 37]];

/// The 1D ramp at `t`, clamped to `[0, 1]`.
pub fn ramp(t: f64) -> Lab {
    let stop = |i: usize| srgb_to_oklab(RAMP_SRGB8[i].map(|v| f64::from(v) / 255.0));
    let t = t.clamp(0.0, 1.0) * 2.0;
    let i = (libm::floor(t) as usize).min(1);
    let f = t - i as f64;
    let (a, b) = (stop(i), stop(i + 1));
    [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * f)
}

/// The hue circle at the angle `theta` radians: OKLCH at the circle's `(L, C)`.
pub fn hue(theta: f64) -> Lab {
    let cc = c(k::CHART_SLOT_HUE_C);
    [
        c(k::CHART_SLOT_HUE_L),
        cc * libm::cos(theta),
        cc * libm::sin(theta),
    ]
}

/// `x` mod `n`, in `[0, n)`.
fn wrap(x: f64, n: f64) -> f64 {
    let r = x % n;
    if r < 0.0 {
        r + n
    } else {
        r
    }
}

/// `round` half up, as the prototype's `Math.round`.
pub fn round(x: f64) -> f64 {
    libm::floor(x + 0.5)
}

/// The count round `θ`: `6·max(1, round(n/6))`, so every pattern closes across the seam.
pub fn n_theta(n: u32) -> u32 {
    6 * (round(f64::from(n) / 6.0) as u32).max(1)
}

/// The rows down for `n` across: `max(1, round(n·H/W))`.
pub fn n_rows(n: u32, aspect: f64) -> u32 {
    (round(f64::from(n) * aspect) as u32).max(1)
}

/// The sphere's `(θ, φ)`: the longitude in `[0, 2π)` and the colatitude from `n̂₃ = +1`.
fn sphere_angles(n: [f64; 3]) -> (f64, f64) {
    let theta = wrap(libm::atan2(n[1], n[0]), TAU);
    let phi = libm::acos(n[2].clamp(-1.0, 1.0));
    (theta, phi)
}

/// How far inside the home range a left axis sits, as a fraction of the range: `2⁻¹⁶`. Don't shrink it below f32's
/// spacing at 1 (`2⁻²⁴`): the shader's `1 − inset` must stay below 1, or a left + axis takes the tile past the edge.
pub const EDGE_INSET: f64 = 1.0 / 65536.0;

/// A coordinate `x` on `[lo, hi]` in chart units, a `±∞` taking the edge on its side, inset by [`EDGE_INSET`] of the
/// range.
fn at_edge(x: f64, [lo, hi]: [f64; 2]) -> f64 {
    let inset = EDGE_INSET * (hi - lo);
    if x == f64::INFINITY {
        hi - inset
    } else if x == f64::NEG_INFINITY {
        lo + inset
    } else {
        x
    }
}

/// Where tile coordinates are laid on a flat chart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Spacing {
    /// `n` across the chart's square, the same size continuing past it: the default.
    #[default]
    ChartUnits,
    /// `n × n` over the compactified `[−1, 1]²`, cells shrinking toward infinity: the plane only.
    Squashed,
}

/// The point's tile coordinates `(X, Y)` for spacing `n` (the module's note).
pub fn tile_xy(p: &Point, g: &Geometry, n: u32, spacing: Spacing) -> [f64; 2] {
    let nf = f64::from(n);
    match *p {
        Point::Sphere(v) => {
            let (theta, phi) = sphere_angles(v);
            let nt = f64::from(n_theta(n));
            [theta / TAU * nt, phi / PI * nt / 2.0]
        }
        Point::Simplex(m) => [nf * (m[1] + m[2] / 2.0), nf * m[2] * 3f64.sqrt() / 2.0],
        Point::Plane { s, .. } if spacing == Spacing::Squashed => {
            // A left axis (s = ±1) and a point whose f32 `tanh` reads ±1 take the edge cell, as in chart units.
            let at = |s: f64| ((s + 1.0) / 2.0).clamp(EDGE_INSET, 1.0 - EDGE_INSET) * nf;
            [at(s[0]), at(s[1])]
        }
        Point::Plane { u, .. } => {
            let ny = f64::from(n_rows(n, g.aspect));
            let x = at_edge(u[0], g.x);
            let y = at_edge(u[1], g.y);
            [
                (x - g.x[0]) / (g.x[1] - g.x[0]) * nf,
                (y - g.y[0]) / (g.y[1] - g.y[0]) * ny,
            ]
        }
        Point::Cylinder { theta, v } => {
            let nt = n_theta(n);
            let ny = f64::from(n_rows(nt, g.aspect));
            let y = at_edge(v, g.y);
            [
                theta / TAU * f64::from(nt),
                (y - g.y[0]) / (g.y[1] - g.y[0]) * ny,
            ]
        }
    }
}

// ── Tilings and swatches ────────────────────────────────────────────────────────────────────────────────────────

/// A tiling of tile coordinates, or of the sphere.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tiling {
    Square,
    Hexagons,
    Triangles,
    Brick,
    /// Stripes along `x`: round `θ` on the cylinder, meridian wedges on the sphere, `m₂` on the simplex.
    StripesX,
    /// Stripes along `y`: along `s` on the cylinder, latitude bands on the sphere, `m₃` on the simplex.
    StripesY,
    /// The sphere's latitude × longitude cells, the square tiling of its `(X, Y)`.
    LatLon,
    /// The sphere's Fibonacci cells: the nearest of `n²` Fibonacci points.
    Fibonacci,
}

/// A tile: its indices, a triangle's orientation, and whether it is a Fibonacci cell (coloured by golden angle).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tile {
    pub i: i64,
    pub j: i64,
    pub o: i64,
    pub cell: bool,
}

const fn tile(i: i64, j: i64, o: i64) -> Tile {
    Tile {
        i,
        j,
        o,
        cell: false,
    }
}

/// Pointy-top hexagons one unit wide: the axial `(q, r)` of `(X, Y)` by cube rounding.
pub fn hex_round(x: f64, y: f64) -> (i64, i64) {
    let r3 = 3f64.sqrt();
    let big_r = 1.0 / r3;
    let qf = (r3 / 3.0 * x - y / 3.0) / big_r;
    let rf = (2.0 / 3.0 * y) / big_r;
    let sf = -qf - rf;
    let (mut q, mut r, s) = (round(qf), round(rf), round(sf));
    let (dq, dr, ds) = ((q - qf).abs(), (r - rf).abs(), (s - sf).abs());
    if dq > dr && dq > ds {
        q = -r - s;
    } else if dr > ds {
        r = -q - s;
    }
    (q as i64, r as i64)
}

/// The tile of `(X, Y)` in a flat `tiling` (SM11's tilings).
pub fn pattern(tiling: Tiling, x: f64, y: f64) -> Tile {
    let fl = |v: f64| libm::floor(v) as i64;
    match tiling {
        Tiling::Square | Tiling::LatLon | Tiling::Fibonacci => tile(fl(x), fl(y), 0),
        Tiling::StripesX => tile(fl(x), 1, 0),
        Tiling::StripesY => tile(1, fl(y), 0),
        Tiling::Brick => {
            let j = fl(y);
            let i = fl((x + j.rem_euclid(2) as f64) / 2.0);
            let half = libm::ceil(j as f64 / 2.0) as i64;
            tile(i - half, j, 0)
        }
        Tiling::Triangles => {
            let jj = y / (3f64.sqrt() / 2.0);
            let ii = x - jj / 2.0;
            let (i, j) = (libm::floor(ii), libm::floor(jj));
            let o = i64::from((ii - i) + (jj - j) > 1.0);
            tile(i as i64, j as i64, o)
        }
        Tiling::Hexagons => {
            let (q, r) = hex_round(x, y);
            tile(q, r, 0)
        }
    }
}

/// The `n` points of the Fibonacci cells, dots and cell edges: `z = 1 − 2(i + ½)/N`, golden-angle longitudes.
// Don't swap in `crate::colour::sites::fib`: that is Site blend's set (a point on each pole), shared with Shape n̂.
pub fn fib_cells(n: usize) -> Vec<[f64; 3]> {
    let ga = PI * (3.0 - 5f64.sqrt());
    (0..n)
        .map(|i| {
            let z = 1.0 - 2.0 * (i as f64 + 0.5) / n as f64;
            let r = (1.0 - z * z).max(0.0).sqrt();
            let t = ga * i as f64;
            [r * libm::cos(t), r * libm::sin(t), z]
        })
        .collect()
}

/// The nearest Fibonacci cell point to `n` and the angle to it.
fn fib_near(v: [f64; 3], points: &[[f64; 3]]) -> (usize, f64) {
    let mut best = (0, -2.0);
    for (i, p) in points.iter().enumerate() {
        let d = v[0] * p[0] + v[1] * p[1] + v[2] * p[2];
        if d > best.1 {
            best = (i, d);
        }
    }
    (best.0, libm::acos(best.1.min(1.0)))
}

/// The tile of `p` in `tiling` at spacing `n`, on any quotient: the Palette's tiling, and what "Left its starting tile"
/// compares.
pub fn tile_of(p: &Point, g: &Geometry, tiling: Tiling, n: u32, spacing: Spacing) -> Tile {
    match *p {
        Point::Sphere(v) if tiling == Tiling::Fibonacci => {
            let (k, _) = fib_near(v, &fib_cells((n * n) as usize));
            Tile {
                i: k as i64,
                j: 0,
                o: 0,
                cell: true,
            }
        }
        Point::Simplex(m) if matches!(tiling, Tiling::StripesX | Tiling::StripesY) => {
            let at = if tiling == Tiling::StripesX {
                m[1]
            } else {
                m[2]
            };
            let kk = (libm::floor(at * f64::from(n)) as i64).min(i64::from(n) - 1);
            if tiling == Tiling::StripesX {
                tile(kk, 1, 0)
            } else {
                tile(1, kk, 0)
            }
        }
        _ => {
            let [x, y] = tile_xy(p, g, n, spacing);
            pattern(tiling, x, y)
        }
    }
}

/// How a tile or a lattice site is coloured.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Swatches {
    /// `(i mod 3, j mod 3)` picks one of nine OKLab swatches, so every neighbour differs.
    #[default]
    Index,
    /// Golden-angle hues by tile.
    Golden,
}

/// The golden-angle swatch of `(i, j)`: hue `((7919 i + 104729 j)·137.50776°) mod 360°` at the golden `(L, C)`.
/// The hue is formed in integers, `137.50776 = 72·190983/100000` and `360 = 72·500000/100000`, so it is exact here and
/// in the shader's 32-bit arithmetic alike; the product in floating point loses whole degrees in f32 a few tiles out.
pub fn golden(i: i64, j: i64) -> Lab {
    let kk = (i * 7919 + j * 104_729).rem_euclid(500_000);
    let h = (kk * 190_983).rem_euclid(500_000) as f64 * 72.0 / 100_000.0;
    let cc = c(k::CHART_SLOT_GOLDEN_C);
    let t = h.to_radians();
    [
        c(k::CHART_SLOT_GOLDEN_L),
        cc * libm::cos(t),
        cc * libm::sin(t),
    ]
}

/// The swatch of `(i, j)` with orientation `o`: by index `(0.72, 0.08(i mod 3 − 1), 0.08(j mod 3 − 1))`, or golden
/// angle of `(2i + o, j)`.
pub fn swatch(sw: Swatches, i: i64, j: i64, o: i64) -> Lab {
    match sw {
        Swatches::Golden => golden(2 * i + o, j),
        Swatches::Index => {
            let cc = c(k::CHART_SLOT_INDEX_C);
            [
                c(k::CHART_SLOT_INDEX_L),
                cc * (i.rem_euclid(3) - 1) as f64,
                cc * (j.rem_euclid(3) - 1) as f64,
            ]
        }
    }
}

/// The index of a cylinder tile's `x` reduced to one turn, for the golden swatches, which repeat by no count: `n_θ`
/// tiles round `θ`, a brick row's `n_θ/2`.
fn turn_reduced(p: &Point, tiling: Tiling, n: u32, i: i64) -> i64 {
    if !matches!(p, Point::Cylinder { .. }) {
        return i;
    }
    let nt = i64::from(n_theta(n));
    let per = if tiling == Tiling::Brick { nt / 2 } else { nt };
    i.rem_euclid(per)
}

/// The Palette's colour of `p`.
pub fn palette_lab(p: &Point, g: &Geometry, pal: &Palette) -> Lab {
    let t = tile_of(p, g, pal.tiling, pal.n, pal.spacing);
    if t.cell {
        return golden(t.i, 0);
    }
    match pal.swatches {
        Swatches::Golden => {
            let i = turn_reduced(p, pal.tiling, pal.n, t.i);
            swatch(Swatches::Golden, i, t.j, t.o)
        }
        Swatches::Index => {
            let mut lab = swatch(Swatches::Index, t.i, t.j, t.o);
            if pal.tiling == Tiling::Triangles {
                lab[0] = if t.o == 1 {
                    c(k::CHART_SLOT_TRI_L_UP)
                } else {
                    c(k::CHART_SLOT_TRI_L_DOWN)
                };
            }
            lab
        }
    }
}

// ── The bases ───────────────────────────────────────────────────────────────────────────────────────────────────

/// A Gradient: Family B over the point.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Gradient {
    /// The one-to-one map: the sphere's 3D, the plane's, cylinder's and simplex's 2D.
    OneToOne,
    /// The Torus: periodic in chart units, one-to-one within a period (the plane and the cylinder).
    Torus,
    /// Along the first axis: round the longitude, along `x`, round `θ`, along `m₂`.
    First,
    /// Along the second axis: pole to pole, along `y`, along `s`, along `m₃`.
    Second,
    /// Out from the centre (the plane).
    Radial,
}

/// The Torus's shape and Repeats.
pub fn torus_constants() -> (f64, f64, f64, f64) {
    (
        c(k::CHART_SLOT_TORUS_R_MAJOR),
        c(k::CHART_SLOT_TORUS_R_MINOR),
        c(k::CHART_SLOT_TORUS_L0),
        c(k::CHART_SLOT_TORUS_R_L),
    )
}

/// The Torus's Repeats offered, "Once across the square" to "8 across".
pub const REPEATS: [u32; 6] = [1, 2, 3, 4, 6, 8];

/// The point's position in Torus periods `(X, Y)` at `repeats` (SM6): on a flat chart the tile coordinates in chart
/// units, whatever the tilings' squashed setting; on the cylinder `X = (θ mod 2π)/2π`, `θ` once round, and `s`
/// repeating `n` times over the square's height.
pub fn torus_xy(p: &Point, g: &Geometry, repeats: u32) -> Option<[f64; 2]> {
    match *p {
        Point::Plane { .. } => Some(tile_xy(p, g, repeats, Spacing::ChartUnits)),
        Point::Cylinder { theta, v } => {
            let y = at_edge(v, g.y);
            Some([
                wrap(theta, TAU) / TAU,
                (y - g.y[0]) / (g.y[1] - g.y[0]) * f64::from(repeats),
            ])
        }
        _ => None,
    }
}

/// One period in chart units `(P, P_y)` at `repeats`: `(x_max − x_min)/n` by `(y_max − y_min)/n_y`; on the cylinder
/// `2π` round `θ` and `(y_max − y_min)/n` along it. What the legend states as the Torus's period.
pub fn torus_period(q: Quotient, g: &Geometry, repeats: u32) -> Option<[f64; 2]> {
    match q {
        Quotient::Plane => Some([
            (g.x[1] - g.x[0]) / f64::from(repeats),
            (g.y[1] - g.y[0]) / f64::from(n_rows(repeats, g.aspect)),
        ]),
        Quotient::Cylinder => Some([TAU, (g.y[1] - g.y[0]) / f64::from(repeats)]),
        _ => None,
    }
}

/// The Torus at the period position `(X, Y)`: `θ = 2πX`, `φ = 2πY`, `c = R + r cos φ`,
/// `(L, a, b) = (L₀ + r_L sin φ, c cos θ, c sin θ)`, each angle taken from the fraction of its period so that one
/// period on is the same colour to rounding.
pub fn torus_at(xy: [f64; 2]) -> Lab {
    let (big_r, r, l0, rl) = torus_constants();
    let th = TAU * (xy[0] - libm::floor(xy[0]));
    let ph = TAU * (xy[1] - libm::floor(xy[1]));
    let cc = big_r + r * libm::cos(ph);
    [
        l0 + rl * libm::sin(ph),
        cc * libm::cos(th),
        cc * libm::sin(th),
    ]
}

/// The Gradient's colour of `p`, `g` the geometry, `repeats` the Torus's; `None` where the quotient does not offer it.
pub fn gradient_lab(p: &Point, g: &Geometry, grad: Gradient, repeats: u32) -> Option<Lab> {
    if !offered_gradients(p.quotient()).contains(&grad) {
        return None;
    }
    Some(match (grad, *p) {
        (Gradient::OneToOne, _) => position_lab(p),
        (Gradient::Torus, _) => torus_at(torus_xy(p, g, repeats)?),
        (Gradient::First, Point::Sphere(v)) => hue(sphere_angles(v).0),
        (Gradient::Second, Point::Sphere(v)) => ramp(sphere_angles(v).1 / PI),
        (Gradient::First, Point::Cylinder { theta, .. }) => hue(wrap(theta, TAU)),
        (Gradient::Second, Point::Cylinder { v, .. }) => {
            ramp((libm::tanh(v / c(k::CHART_SLOT_CYLINDER_KAPPA)) + 1.0) / 2.0)
        }
        (Gradient::First, Point::Simplex(m)) => ramp(m[1]),
        (Gradient::Second, Point::Simplex(m)) => ramp(m[2]),
        (Gradient::First, Point::Plane { s, .. }) => ramp((s[0] + 1.0) / 2.0),
        (Gradient::Second, Point::Plane { s, .. }) => ramp((s[1] + 1.0) / 2.0),
        (Gradient::Radial, Point::Plane { s, .. }) => {
            ramp(libm::hypot(s[0], s[1]) / std::f64::consts::SQRT_2)
        }
        _ => return None,
    })
}

/// The flat lattice of a flat Site blend.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Lattice {
    Square,
    #[default]
    Hex,
}

/// A Site blend over a flat point: lattice sites in tile coordinates, flat distance `−|(X, Y) − p|²`, Shape n̂'s
/// kernels and blend spaces.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlatSites {
    pub lattice: Lattice,
    pub n: u32,
    pub swatches: Swatches,
    pub kernel: Kernel,
    pub space: Space,
}

impl Default for FlatSites {
    fn default() -> Self {
        FlatSites {
            lattice: Lattice::Hex,
            n: c(k::CHART_SLOT_TILES_ACROSS) as u32,
            swatches: Swatches::Index,
            kernel: Kernel::Vmf { kappa: 3.0 },
            space: Space::Oklab,
        }
    }
}

/// The flat Site blend's colour of `p`, linear sRGB: the 5 × 5 lattice sites round the point, each at its similarity
/// and its swatch, through Shape n̂'s kernel weights and blend.
// The plan is unclear here; chose Shape n̂'s kernels and blend spaces because colour composition §1.5 names them.
pub fn flat_sites_linear(p: &Point, g: &Geometry, fs: &FlatSites) -> [f64; 3] {
    let [x, y] = tile_xy(p, g, fs.n, Spacing::ChartUnits);
    let per = match p {
        Point::Cylinder { .. } => Some(i64::from(n_theta(fs.n))),
        _ => None,
    };
    let index = |i: i64| per.map_or(i, |n| i.rem_euclid(n));
    let mut d = Vec::with_capacity(25);
    let mut colours = Vec::with_capacity(25);
    match fs.lattice {
        Lattice::Hex => {
            let (q0, r0) = hex_round(x, y);
            for dq in -2..=2 {
                for dr in -2..=2 {
                    let (q, r) = (q0 + dq, r0 + dr);
                    let px = q as f64 + r as f64 / 2.0;
                    let py = r as f64 * 3f64.sqrt() / 2.0;
                    d.push(-((x - px).powi(2) + (y - py).powi(2)));
                    colours.push(swatch(fs.swatches, index(q), r, 0));
                }
            }
        }
        Lattice::Square => {
            let (i0, j0) = (libm::floor(x) as i64, libm::floor(y) as i64);
            for di in -2..=2 {
                for dj in -2..=2 {
                    let (i, j) = (i0 + di, j0 + dj);
                    d.push(-((x - i as f64 - 0.5).powi(2) + (y - j as f64 - 0.5).powi(2)));
                    colours.push(swatch(fs.swatches, index(i), j, 0));
                }
            }
        }
    }
    site_blend::mean(fs.space, &site_blend::weights(fs.kernel, &d), &colours)
}

/// The Palette: each tile one swatch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub tiling: Tiling,
    pub n: u32,
    pub swatches: Swatches,
    pub spacing: Spacing,
}

/// A base.
#[derive(Clone, Debug, PartialEq)]
pub enum Base {
    Gradient {
        kind: Gradient,
        repeats: u32,
    },
    /// The sphere's Site blend: Shape n̂'s node at these settings, one code path.
    SphereSites(site_blend::Preset),
    FlatSites(FlatSites),
    Palette(Palette),
}

/// The base's kind, as the node's choice lists it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BaseKind {
    Gradient,
    SiteBlend,
    Palette,
}

impl Base {
    pub fn kind(&self) -> BaseKind {
        match self {
            Base::Gradient { .. } => BaseKind::Gradient,
            Base::SphereSites(_) | Base::FlatSites(_) => BaseKind::SiteBlend,
            Base::Palette(_) => BaseKind::Palette,
        }
    }
}

// ── Layers ──────────────────────────────────────────────────────────────────────────────────────────────────────

/// A layer's band pattern.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pattern {
    /// Within 0.045 of a whole `X` or `Y` (on the sphere, latitude and longitude lines).
    Grid,
    /// `⌊X⌋ + ⌊Y⌋` odd.
    Checker,
    HexEdges,
    TriEdges,
    BrickEdges,
    /// `⌊X⌋` odd (meridian stripes on the sphere).
    StripesX,
    /// `⌊Y⌋` odd (latitude bands on the sphere).
    StripesY,
    /// Within 0.045 of a whole distance from the chart's centre.
    Rings,
    /// Within 0.13 of a cell centre (on the sphere, of a Fibonacci point).
    Dots,
    /// The sphere's Fibonacci cell edges.
    FibEdges,
}

/// A layer's colour, OKLab `(L, 0, 0)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum LayerColour {
    #[default]
    Dark,
    Light,
    Black,
    White,
}

impl LayerColour {
    pub const ALL: [LayerColour; 4] = [
        LayerColour::Dark,
        LayerColour::Light,
        LayerColour::Black,
        LayerColour::White,
    ];

    pub fn lab(self) -> Lab {
        let l = match self {
            LayerColour::Dark => 0.25,
            LayerColour::Light => 0.96,
            LayerColour::Black => 0.08,
            LayerColour::White => 1.0,
        };
        [l, 0.0, 0.0]
    }
}

/// One layer: its pattern, spacing `n` across, colour and opacity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layer {
    pub pattern: Pattern,
    pub n: u32,
    pub colour: LayerColour,
    pub opacity: f64,
}

/// The layer spacings offered.
pub const LAYER_N: [u32; 6] = [4, 6, 8, 12, 18, 24];
/// The layer opacities offered.
pub const OPACITIES: [f64; 4] = [0.25, 0.5, 0.75, 1.0];

/// Whether `layer`'s pattern is in band at `p`; `spacing` is the tilings' setting.
pub fn in_band(p: &Point, g: &Geometry, layer: &Layer, spacing: Spacing) -> bool {
    let lw = c(k::CHART_SLOT_LINE_HALF);
    if let Point::Sphere(v) = *p {
        if matches!(layer.pattern, Pattern::Dots | Pattern::FibEdges) {
            let nn = (layer.n * layer.n) as usize;
            let pts = fib_cells(nn);
            let sp = (4.0 * PI / nn as f64).sqrt();
            let (kk, ang) = fib_near(v, &pts);
            if layer.pattern == Pattern::Dots {
                return ang < c(k::CHART_SLOT_DOT_RADIUS) * sp;
            }
            let a = if v[2].abs() < 0.9 {
                [0.0, 0.0, 1.0]
            } else {
                [1.0, 0.0, 0.0]
            };
            let cross = |x: [f64; 3], y: [f64; 3]| {
                [
                    x[1] * y[2] - x[2] * y[1],
                    x[2] * y[0] - x[0] * y[2],
                    x[0] * y[1] - x[1] * y[0],
                ]
            };
            let t1 = cross(v, a);
            let l = (t1[0] * t1[0] + t1[1] * t1[1] + t1[2] * t1[2]).sqrt();
            let t1 = t1.map(|x| x / l);
            let t2 = cross(v, t1);
            let e = lw * sp;
            return [[e, 0.0], [-e, 0.0], [0.0, e], [0.0, -e]]
                .iter()
                .any(|[da, db]| {
                    let m = [0, 1, 2].map(|i| v[i] + da * t1[i] + db * t2[i]);
                    let l = (m[0] * m[0] + m[1] * m[1] + m[2] * m[2]).sqrt();
                    fib_near(m.map(|x| x / l), &pts).0 != kk
                });
        }
    }
    let [x, y] = tile_xy(p, g, layer.n, spacing);
    let odd = |v: f64| (libm::floor(v) as i64).rem_euclid(2) == 1;
    match layer.pattern {
        Pattern::Grid => (x - round(x)).abs() < lw || (y - round(y)).abs() < lw,
        Pattern::Checker => (libm::floor(x) as i64 + libm::floor(y) as i64).rem_euclid(2) == 1,
        Pattern::StripesX => odd(x),
        Pattern::StripesY => odd(y),
        Pattern::Dots => {
            libm::hypot(x - libm::floor(x) - 0.5, y - libm::floor(y) - 0.5)
                < c(k::CHART_SLOT_DOT_RADIUS)
        }
        Pattern::Rings => {
            let centre = match p {
                Point::Simplex(_) => Point::Simplex([1.0 / 3.0; 3]),
                Point::Cylinder { theta, .. } => Point::Cylinder {
                    theta: *theta,
                    v: (g.y[0] + g.y[1]) / 2.0,
                },
                _ => Point::chart([(g.x[0] + g.x[1]) / 2.0, (g.y[0] + g.y[1]) / 2.0]),
            };
            let cxy = tile_xy(&centre, g, layer.n, spacing);
            let r = libm::hypot(x - cxy[0], y - cxy[1]);
            (r - round(r)).abs() < lw
        }
        Pattern::HexEdges | Pattern::TriEdges | Pattern::BrickEdges => {
            let tiling = match layer.pattern {
                Pattern::HexEdges => Tiling::Hexagons,
                Pattern::TriEdges => Tiling::Triangles,
                _ => Tiling::Brick,
            };
            let a = pattern(tiling, x, y);
            ![[lw, 0.0], [-lw, 0.0], [0.0, lw], [0.0, -lw]]
                .iter()
                .all(|[dx, dy]| pattern(tiling, x + dx, y + dy) == a)
        }
        Pattern::FibEdges => false,
    }
}

/// Mixes the layers over `lab` in order, each `c ← (1 − α)c + α·c_layer` in OKLab wherever it is in band.
pub fn apply_layers(
    p: &Point,
    g: &Geometry,
    layers: &[Layer],
    spacing: Spacing,
    mut lab: Lab,
) -> Lab {
    for layer in layers {
        if !in_band(p, g, layer, spacing) {
            continue;
        }
        let cl = layer.colour.lab();
        let a = layer.opacity;
        lab = [0, 1, 2].map(|i| lab[i] * (1.0 - a) + cl[i] * a);
    }
    lab
}

// ── What each quotient offers ───────────────────────────────────────────────────────────────────────────────────

/// The Gradients a quotient offers, in the picker's order (SM11's table).
pub fn offered_gradients(q: Quotient) -> &'static [Gradient] {
    use Gradient::*;
    match q {
        Quotient::Sphere => &[OneToOne, First, Second],
        Quotient::Plane => &[OneToOne, Torus, First, Second, Radial],
        Quotient::Cylinder => &[OneToOne, Torus, First, Second],
        Quotient::Simplex => &[OneToOne, First, Second],
    }
}

/// The Palette's tilings a quotient offers.
pub fn offered_tilings(q: Quotient) -> &'static [Tiling] {
    use Tiling::*;
    match q {
        Quotient::Sphere => &[LatLon, Fibonacci, StripesX, StripesY],
        Quotient::Plane | Quotient::Cylinder => {
            &[Square, Hexagons, Triangles, Brick, StripesX, StripesY]
        }
        Quotient::Simplex => &[Triangles, StripesX, StripesY],
    }
}

/// The layers a quotient offers: on the sphere its own (no flat tile edges, no rings).
pub fn offered_layers(q: Quotient) -> &'static [Pattern] {
    use Pattern::*;
    match q {
        Quotient::Sphere => &[Grid, Checker, StripesX, StripesY, FibEdges, Dots],
        _ => &[
            Grid, Checker, HexEdges, TriEdges, BrickEdges, StripesX, StripesY, Rings, Dots,
        ],
    }
}

/// The bases a quotient offers (Picture is its own task's).
pub fn offered_bases(_q: Quotient) -> &'static [BaseKind] {
    &[BaseKind::Gradient, BaseKind::SiteBlend, BaseKind::Palette]
}

/// Whether a brightness after `base` on `q` leaves the picture no longer one-to-one: every Gradient but the plane's
/// 2D, the sphere's longitude and the cylinder's round `θ` spends `L` on position.
pub fn spends_l(q: Quotient, base: &Base) -> bool {
    match base {
        Base::Gradient { kind, .. } => match q {
            Quotient::Sphere => *kind != Gradient::First,
            Quotient::Cylinder => *kind != Gradient::First,
            Quotient::Plane => *kind != Gradient::OneToOne,
            Quotient::Simplex => *kind != Gradient::OneToOne,
        },
        _ => false,
    }
}

// ── The slot ────────────────────────────────────────────────────────────────────────────────────────────────────

/// Chart position's colour slot: one base and its layers, in order.
#[derive(Clone, Debug, PartialEq)]
pub struct Slot {
    pub base: Base,
    pub layers: Vec<Layer>,
    /// Where the flat tilings and layers are laid.
    pub spacing: Spacing,
    pub geometry: Geometry,
}

impl Default for Slot {
    /// The one-to-one gradient and no layers: the State map's colour.
    fn default() -> Self {
        Slot {
            base: Base::Gradient {
                kind: Gradient::OneToOne,
                repeats: c(k::CHART_SLOT_TORUS_REPEATS) as u32,
            },
            layers: Vec::new(),
            spacing: Spacing::ChartUnits,
            geometry: Geometry::default(),
        }
    }
}

/// Why the slot does not colour a point.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// The base is not offered on the point's quotient.
    Base(Quotient),
    /// A layer is not offered on the point's quotient.
    Layer(Quotient, Pattern),
    /// The two points of a brightness lie on different quotients.
    Mixed(Quotient, Quotient),
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refused::Base(q) => write!(f, "the base is not offered on the {q:?} quotient"),
            Refused::Layer(q, p) => {
                write!(f, "the layer {p:?} is not offered on the {q:?} quotient")
            }
            Refused::Mixed(a, b) => write!(
                f,
                "the two sources lie on different quotients, {a:?} and {b:?}"
            ),
        }
    }
}

/// The base's colour: OKLab, or, for the sphere's Site blend and a flat Site blend, Shape n̂'s linear sRGB as it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Colour {
    Lab(Lab),
    Linear([f64; 3]),
}

impl Colour {
    pub fn lab(self) -> Lab {
        match self {
            Colour::Lab(l) => l,
            Colour::Linear(rgb) => linear_to_oklab(rgb),
        }
    }

    pub fn linear(self) -> [f64; 3] {
        match self {
            Colour::Lab(l) => oklab_to_linear(l),
            Colour::Linear(rgb) => rgb,
        }
    }
}

impl Slot {
    /// The base's colour of `p`.
    pub fn base(&self, p: &Point) -> Result<Colour, Refused> {
        let q = p.quotient();
        let g = &self.geometry;
        match &self.base {
            Base::Gradient { kind, repeats } => gradient_lab(p, g, *kind, *repeats)
                .map(Colour::Lab)
                .ok_or(Refused::Base(q)),
            Base::SphereSites(preset) => match p {
                Point::Sphere(n) => Ok(Colour::Linear(preset.colour(*n))),
                _ => Err(Refused::Base(q)),
            },
            Base::FlatSites(fs) => match p {
                Point::Sphere(_) => Err(Refused::Base(q)),
                _ => Ok(Colour::Linear(flat_sites_linear(p, g, fs))),
            },
            Base::Palette(pal) => {
                if !offered_tilings(q).contains(&pal.tiling)
                    || (pal.spacing == Spacing::Squashed && q != Quotient::Plane)
                {
                    return Err(Refused::Base(q));
                }
                Ok(Colour::Lab(palette_lab(p, g, pal)))
            }
        }
    }

    /// The slot's colour of `p`: the base, then each layer in order. The base's own colour is kept as it is where no
    /// layer is in band, so the sphere's Site blend is Shape n̂'s to the bit.
    pub fn colour(&self, p: &Point) -> Result<Colour, Refused> {
        let q = p.quotient();
        if let Some(l) = self
            .layers
            .iter()
            .find(|l| !offered_layers(q).contains(&l.pattern))
        {
            return Err(Refused::Layer(q, l.pattern));
        }
        let base = self.base(p)?;
        let any = self
            .layers
            .iter()
            .any(|l| l.opacity != 0.0 && in_band(p, &self.geometry, l, self.spacing));
        if !any {
            return Ok(base);
        }
        Ok(Colour::Lab(apply_layers(
            p,
            &self.geometry,
            &self.layers,
            self.spacing,
            base.lab(),
        )))
    }
}

// ── The brightness occupants (outside the colour slot) ─────────────────────────────────────────────────────────

/// The point's embedding for Displacement: `n̂`, `(cos θ, sin θ, s)` with `s = tanh(v/κ)`, `(sₓ, s_y)` or the masses.
/// A distance only, never a colour.
pub fn embed(p: &Point) -> Vec<f64> {
    match *p {
        Point::Sphere(n) => n.to_vec(),
        Point::Cylinder { theta, v } => vec![
            libm::cos(theta),
            libm::sin(theta),
            libm::tanh(v / c(k::CHART_SLOT_CYLINDER_KAPPA)),
        ],
        Point::Plane { s, .. } => s.to_vec(),
        Point::Simplex(m) => m.to_vec(),
    }
}

/// Displacement since `t = 0`: `B = 0.18 + 0.66·min(1, |e(t) − e(0)|/(½·D))`, `D` the quotient's diameter.
pub fn displacement(now: &Point, start: &Point) -> Result<f64, Refused> {
    let (a, b) = (now.quotient(), start.quotient());
    if a != b {
        return Err(Refused::Mixed(a, b));
    }
    let (e, e0) = (embed(now), embed(start));
    let d = e
        .iter()
        .zip(&e0)
        .map(|(x, y)| (x - y) * (x - y))
        .sum::<f64>()
        .sqrt();
    Ok(c(k::CHART_SLOT_DISP_FLOOR)
        + c(k::CHART_SLOT_DISP_SPAN) * (d / (0.5 * a.diameter())).min(1.0))
}

/// The tile "Left its starting tile" compares under `slot`: the Torus's own period cell `(⌊X⌋, ⌊Y⌋)` under a Torus
/// base, else the Palette's tile (the slot's Palette, or the default one: square tiles, 6 across), a cylinder's index
/// reduced to one turn.
pub fn starting_tile(slot: &Slot, p: &Point) -> Tile {
    let g = &slot.geometry;
    if let Base::Gradient {
        kind: Gradient::Torus,
        repeats,
    } = slot.base
    {
        if let Some([x, y]) = torus_xy(p, g, repeats) {
            return tile(libm::floor(x) as i64, libm::floor(y) as i64, 0);
        }
    }
    let pal = match &slot.base {
        Base::Palette(pal) if offered_tilings(p.quotient()).contains(&pal.tiling) => *pal,
        _ => Palette {
            tiling: offered_tilings(p.quotient())[0],
            n: c(k::CHART_SLOT_TILES_ACROSS) as u32,
            swatches: Swatches::Index,
            spacing: Spacing::ChartUnits,
        },
    };
    let t = tile_of(p, g, pal.tiling, pal.n, pal.spacing);
    Tile {
        i: turn_reduced(p, pal.tiling, pal.n, t.i),
        ..t
    }
}

/// Left its starting tile: `B = 0.30` where the tile [`starting_tile`] gives is the same at `t` and `t = 0`, else 0.78.
pub fn left_tile(slot: &Slot, now: &Point, start: &Point) -> Result<f64, Refused> {
    let (a, b) = (now.quotient(), start.quotient());
    if a != b {
        return Err(Refused::Mixed(a, b));
    }
    Ok(if starting_tile(slot, now) == starting_tile(slot, start) {
        c(k::CHART_SLOT_TILE_SAME)
    } else {
        c(k::CHART_SLOT_TILE_LEFT)
    })
}

// ── The colour node's parameters ───────────────────────────────────────────────────────────────────────────────

/// The node's `gradient` choice, in order.
pub const GRADIENTS: [Gradient; 5] = [
    Gradient::OneToOne,
    Gradient::Torus,
    Gradient::First,
    Gradient::Second,
    Gradient::Radial,
];

/// The node's `tiling` choice, in order.
pub const TILINGS: [Tiling; 8] = [
    Tiling::Square,
    Tiling::Hexagons,
    Tiling::Triangles,
    Tiling::Brick,
    Tiling::StripesX,
    Tiling::StripesY,
    Tiling::LatLon,
    Tiling::Fibonacci,
];

/// The node's `tiles` choice: tiles across the square.
pub const TILES: [u32; 6] = LAYER_N;

/// A layer slot's `pattern` choice after "None", in order.
pub const PATTERNS: [Pattern; 10] = [
    Pattern::Grid,
    Pattern::Checker,
    Pattern::HexEdges,
    Pattern::TriEdges,
    Pattern::BrickEdges,
    Pattern::StripesX,
    Pattern::StripesY,
    Pattern::Rings,
    Pattern::Dots,
    Pattern::FibEdges,
];

/// The layer slots the node has.
pub const LAYER_SLOTS: usize = 3;

/// One layer slot's parameters: its pattern (0 none, then [`PATTERNS`]), spacing (an index into [`LAYER_N`]), colour
/// (an index into [`LayerColour::ALL`]) and opacity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayerParams {
    pub pattern: u32,
    pub n: u32,
    pub colour: u32,
    pub opacity: f64,
}

impl Default for LayerParams {
    fn default() -> Self {
        LayerParams {
            pattern: 0,
            n: 1,
            colour: 0,
            opacity: 0.5,
        }
    }
}

/// The colour node's parameters as its uniforms hold them: choices as their indices.
#[derive(Clone, Debug, PartialEq)]
pub struct NodeParams {
    /// 0 Gradient, 1 Site blend, 2 Palette.
    pub base: u32,
    pub gradient: u32,
    /// An index into [`REPEATS`].
    pub repeats: u32,
    pub tiling: u32,
    /// An index into [`TILES`].
    pub tiles: u32,
    /// 0 index, 1 golden angle.
    pub swatches: u32,
    /// 0 chart units, 1 the squashed square.
    pub spacing: u32,
    /// 0 hexagons, 1 square.
    pub lattice: u32,
    /// Shape n̂'s Site blend's `kernel` choice: 0 vMF, then top 2, 3, 4, 6, then nearest.
    pub kernel: u32,
    pub sharpness: f64,
    /// 0 OKLab, 1 RGB.
    pub space: u32,
    /// The sphere's sites and their swatches.
    pub sites: Vec<[f64; 3]>,
    pub colours: Vec<Swatch>,
    pub layers: [LayerParams; LAYER_SLOTS],
    /// `H/W` of the target's home rectangle on screen.
    pub aspect: f64,
}

impl Default for NodeParams {
    fn default() -> Self {
        let (l, cc) = crate::colour::swatch::preset_lc();
        NodeParams {
            base: 0,
            gradient: 0,
            repeats: REPEATS
                .iter()
                .position(|&r| f64::from(r) == c(k::CHART_SLOT_TORUS_REPEATS))
                .unwrap_or(0) as u32,
            tiling: 0,
            tiles: TILES
                .iter()
                .position(|&t| f64::from(t) == c(k::CHART_SLOT_TILES_ACROSS))
                .unwrap_or(0) as u32,
            swatches: 0,
            spacing: 0,
            lattice: 0,
            kernel: 0,
            sharpness: 3.0,
            space: 0,
            sites: crate::colour::sites::axes6(),
            colours: crate::colour::swatch::full_oklab(l, cc),
            layers: [LayerParams::default(); LAYER_SLOTS],
            aspect: 1.0,
        }
    }
}

impl NodeParams {
    /// The parameters `value` gives by name, each missing one its default.
    pub fn from_values(value: &dyn Fn(&str) -> Option<Vec<f64>>) -> NodeParams {
        let d = NodeParams::default();
        let one = |name: &str, or: f64| value(name).and_then(|v| v.first().copied()).unwrap_or(or);
        let index = |name: &str, or: u32| one(name, f64::from(or)).max(0.0) as u32;
        let triples = |name: &str, or: &[[f64; 3]]| {
            value(name).map_or_else(
                || or.to_vec(),
                |v| v.chunks_exact(3).map(|t| [t[0], t[1], t[2]]).collect(),
            )
        };
        let layer = |s: usize| {
            let l = d.layers[s];
            let name = |p: &str| format!("layer{}_{p}", s + 1);
            LayerParams {
                pattern: index(&name("pattern"), l.pattern),
                n: index(&name("n"), l.n),
                colour: index(&name("colour"), l.colour),
                opacity: one(&name("opacity"), l.opacity),
            }
        };
        NodeParams {
            base: index("base", d.base),
            gradient: index("gradient", d.gradient),
            repeats: index("repeats", d.repeats),
            tiling: index("tiling", d.tiling),
            tiles: index("tiles", d.tiles),
            swatches: index("swatches", d.swatches),
            spacing: index("spacing", d.spacing),
            lattice: index("lattice", d.lattice),
            kernel: index("kernel", d.kernel),
            sharpness: one("sharpness", d.sharpness),
            space: index("space", d.space),
            sites: triples("sites", &d.sites),
            colours: triples("colours", &d.colours),
            layers: [layer(0), layer(1), layer(2)],
            aspect: one("aspect", d.aspect),
        }
    }

    /// Whether the base is the one-to-one gradient with no layer drawn: the State map's own colour.
    pub fn is_default_gradient(&self) -> bool {
        self.base == 0
            && self.gradient == 0
            && self
                .layers
                .iter()
                .all(|l| l.pattern == 0 || l.opacity == 0.0)
    }

    /// Shape n̂'s Site blend kernel the `kernel` choice names.
    pub fn kernel(&self) -> Kernel {
        let kept = site_blend::KEPT;
        match self.kernel as usize {
            0 => Kernel::Vmf {
                kappa: self.sharpness,
            },
            at if at <= kept.len() => Kernel::TopK {
                k: kept[at - 1],
                ks: self.sharpness,
            },
            _ => Kernel::Nearest,
        }
    }

    fn space(&self) -> Space {
        if self.space == 1 {
            Space::Rgb
        } else {
            Space::Oklab
        }
    }

    /// The slot these parameters make on quotient `q`. A choice `q` does not offer takes `q`'s first, as the
    /// prototype's pickers do, and a layer `q` does not offer is left out.
    // The plan is unclear here; chose one "Tiles across" and one choice list per setting: controls are declared once.
    // A choice the point's quotient lacks takes the quotient's first.
    pub fn slot(&self, q: Quotient) -> Slot {
        let pick = |list: &[Gradient], at: u32| {
            GRADIENTS
                .get(at as usize)
                .filter(|g| list.contains(g))
                .copied()
                .unwrap_or(list[0])
        };
        let tiles = TILES[(self.tiles as usize).min(TILES.len() - 1)];
        let swatches = if self.swatches == 1 {
            Swatches::Golden
        } else {
            Swatches::Index
        };
        let spacing = if self.spacing == 1 && q == Quotient::Plane {
            Spacing::Squashed
        } else {
            Spacing::ChartUnits
        };
        let base = match self.base {
            1 if q == Quotient::Sphere => Base::SphereSites(site_blend::Preset {
                kernel: self.kernel(),
                space: self.space(),
                sites: self.sites.clone(),
                colours: self.colours.clone(),
            }),
            1 => Base::FlatSites(FlatSites {
                lattice: if self.lattice == 1 {
                    Lattice::Square
                } else {
                    Lattice::Hex
                },
                n: tiles,
                swatches,
                kernel: self.kernel(),
                space: self.space(),
            }),
            2 => {
                let offered = offered_tilings(q);
                let tiling = TILINGS
                    .get(self.tiling as usize)
                    .filter(|t| offered.contains(t))
                    .copied()
                    .unwrap_or(offered[0]);
                Base::Palette(Palette {
                    tiling,
                    n: tiles,
                    swatches,
                    spacing,
                })
            }
            _ => Base::Gradient {
                kind: pick(offered_gradients(q), self.gradient),
                repeats: REPEATS[(self.repeats as usize).min(REPEATS.len() - 1)],
            },
        };
        let layers = self
            .layers
            .iter()
            .filter_map(|l| {
                let pattern = *PATTERNS.get((l.pattern as usize).checked_sub(1)?)?;
                offered_layers(q).contains(&pattern).then(|| Layer {
                    pattern,
                    n: LAYER_N[(l.n as usize).min(LAYER_N.len() - 1)],
                    colour: LayerColour::ALL[(l.colour as usize).min(3)],
                    opacity: l.opacity.clamp(0.0, 1.0),
                })
            })
            .collect();
        Slot {
            base,
            layers,
            spacing,
            geometry: Geometry {
                aspect: self.aspect,
                ..Geometry::default()
            },
        }
    }
}
