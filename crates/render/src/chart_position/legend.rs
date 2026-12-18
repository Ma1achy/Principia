//! The state map's legend block (state map SM9; render_gui_spec §G6): Chart position's colour slot, its base and
//! layers with no brightness, drawn over the target chart in the chart's own aspect ratio, and the mark of the hovered
//! system where it is now.
//!
//! **The picture** ([`picture`]). Each texel is the colour the node draws a system on the chart at the texel's centre,
//! through the node's CPU twin ([`super::result_colour_with`]), so the block and the figure are one map. A flat chart's
//! home rectangle `[0, 1]²` in chart units, `y` up; the shape sphere equirectangular, `θ` across from 0 and the
//! colatitude down from `n̂₃ = +1`, 2 : 1; the mass simplex as its triangle, `m₁` bottom left, `m₂` bottom right, `m₃`
//! at the top, [`PAST_SIMPLEX_SRGB8`] past it.
//!
//! **The mark** ([`mark`]). Where a field `f` (the source's, [`super::field`]) puts the system on the picture, as
//! fractions across and down, and whether it is inside: a system past the picture (a left axis's `±∞`, a point past
//! the home rectangle) is held to its edge and drawn grey there; the sphere's `θ` is wrapped. A result with no point
//! is not marked, and [`Mark::Unmarked`] says why.

use super::slot::{NodeParams, Point};
use super::{code, decode, result_colour_with, simplex_edge, units, Quotient, Status, Window};

/// The colour past the simplex's triangle (SM9, the prototype's `smLegend`).
pub const PAST_SIMPLEX_SRGB8: [u8; 3] = [18, 19, 21];

/// The texels across a picture (a look choice: the band draws the block at most this many points wide).
pub const WIDTH: usize = 96;

/// The target chart's shape on the legend.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// A flat chart's home rectangle.
    Plane,
    /// The shape sphere, equirectangular.
    Sphere,
    /// The mass simplex's triangle.
    Simplex,
}

impl Shape {
    /// The shape of a field's quotient.
    pub fn of(q: Quotient) -> Shape {
        match q {
            Quotient::Plane => Shape::Plane,
            Quotient::Sphere => Shape::Sphere,
            Quotient::Simplex => Shape::Simplex,
        }
    }

    /// Height over width on screen: the node's `aspect` on a flat chart, 1/2 on the sphere, `√3/2` on the simplex.
    pub fn aspect(self, params: &NodeParams) -> f64 {
        match self {
            Shape::Plane => params.aspect,
            Shape::Sphere => 0.5,
            Shape::Simplex => libm::sqrt(3.0) / 2.0,
        }
    }

    fn quotient(self) -> Quotient {
        match self {
            Shape::Plane => Quotient::Plane,
            Shape::Sphere => Quotient::Sphere,
            Shape::Simplex => Quotient::Simplex,
        }
    }
}

/// The colour slot over the target chart: 8-bit sRGB texels, row by row from the top.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub shape: Shape,
    /// Texels across and down.
    pub size: [usize; 2],
    pub texels: Vec<[u8; 3]>,
}

impl Picture {
    /// Texel `(i, j)`, `j` down from the top.
    pub fn at(&self, i: usize, j: usize) -> [u8; 3] {
        self.texels[j * self.size[0] + i]
    }
}

/// The field of a system on the chart at the picture's point `(x, y)`, fractions across and down; none past the
/// simplex's triangle. `view` is whether the node draws in the View frame.
pub fn field_at(shape: Shape, x: f64, y: f64, view: bool) -> Option<[f32; 4]> {
    let on = code(Status::On, shape.quotient());
    Some(match shape {
        Shape::Plane => [x as f32, (1.0 - y) as f32, if view { 1.0 } else { 0.0 }, on],
        Shape::Sphere => {
            let (theta, phi) = (core::f64::consts::TAU * x, core::f64::consts::PI * y);
            let s = libm::sin(phi);
            [
                (s * libm::cos(theta)) as f32,
                (s * libm::sin(theta)) as f32,
                libm::cos(phi) as f32,
                on,
            ]
        }
        Shape::Simplex => {
            let m3 = 1.0 - y;
            let m2 = x - m3 / 2.0;
            let m1 = 1.0 - m2 - m3;
            if m1 < 0.0 || m2 < 0.0 {
                return None;
            }
            // The chart's shear, inverted: u = m₂, v = m₃/(1 − u).
            let v = if m1 + m3 > 0.0 { m3 / (m1 + m3) } else { 0.0 };
            [m2 as f32, v as f32, 0.0, on]
        }
    })
}

/// The 8-bit sRGB code of a linear colour, as the shader's output is stored.
fn srgb8(c: [f32; 3]) -> [u8; 3] {
    c.map(|x| crate::colour::outcome::encode8(f64::from(x)))
}

/// The colour slot of `params` over `shape`, `width` texels across, `window` the View frame's and `view` whether the
/// node draws in it. A texel the node draws no colour for (a base the quotient refuses) takes the simplex's ground.
pub fn picture(
    shape: Shape,
    params: &NodeParams,
    window: &Window,
    view: bool,
    width: usize,
) -> Picture {
    let height = ((width as f64 * shape.aspect(params)).round() as usize).max(1);
    let mut texels = Vec::with_capacity(width * height);
    for j in 0..height {
        for i in 0..width {
            let (x, y) = (
                (i as f64 + 0.5) / width as f64,
                (j as f64 + 0.5) / height as f64,
            );
            let colour = field_at(shape, x, y, view)
                .and_then(|f| result_colour_with(f, params, window, [0.0; 3], [0.0; 3]))
                .map_or(PAST_SIMPLEX_SRGB8, srgb8);
            texels.push(colour);
        }
    }
    Picture {
        shape,
        size: [width, height],
        texels,
    }
}

/// Where the hovered system is on the picture, or why it is not marked.
#[derive(Clone, Debug, PartialEq)]
pub enum Mark {
    At {
        /// Fractions across and down the picture, each in `[0, 1]`: held to the edge where the system is past it.
        at: [f64; 2],
        /// On the chart and inside the picture: drawn white, else grey at the edge.
        inside: bool,
        /// What the readout says of it.
        readout: String,
    },
    /// Not marked, and why.
    Unmarked(String),
}

/// The mark of the field `f`.
pub fn mark(f: [f32; 4]) -> Mark {
    let Some((status, quotient)) = decode(f[3]) else {
        return Mark::Unmarked("this pixel's system has no value".to_owned());
    };
    let why = match status {
        Status::On | Status::Left | Status::PastEdge => None,
        Status::LeftNone => {
            Some("this pixel's system has left the target chart: a shown coordinate has no value")
        }
        Status::PastEdgeNone => {
            Some("its nearest point is past the target's bounded edge: not shown")
        }
        Status::Undetermined => Some("this pixel's run failed: where it is now is undetermined"),
        Status::Ended => Some("this pixel's run has ended: drawn in its outcome's colour"),
        Status::Blank => Some("this pixel is not a system on the target chart"),
    };
    if let Some(why) = why {
        return Mark::Unmarked(why.to_owned());
    }
    let on = status == Status::On;
    let fraction = |x: f64| if x.is_nan() { 0.5 } else { x.clamp(0.0, 1.0) };
    let (raw, now) = match quotient {
        Quotient::Plane => {
            let [u, v] = [units(f[0]), units(f[1])];
            (
                [u, 1.0 - v],
                format!("this pixel's system now: ({u:.3}, {v:.3})"),
            )
        }
        Quotient::Sphere => {
            let [x, y, z] = [f[0], f[1], f[2]].map(f64::from);
            let theta = libm::atan2(y, x).rem_euclid(core::f64::consts::TAU);
            let phi = libm::atan2(libm::hypot(x, y), z);
            (
                [theta / core::f64::consts::TAU, phi / core::f64::consts::PI],
                format!(
                    "this pixel's system now: θ {:.1}°, φ {:.1}°",
                    theta.to_degrees(),
                    phi.to_degrees()
                ),
            )
        }
        Quotient::Simplex => {
            let Point::Simplex([m1, m2, m3]) = Point::simplex_uv([f[0], f[1]].map(simplex_edge))
            else {
                unreachable!("simplex_uv gives the simplex");
            };
            (
                [m2 + m3 / 2.0, 1.0 - m3],
                format!("this pixel's system now: m = ({m1:.3}, {m2:.3}, {m3:.3})"),
            )
        }
    };
    let within = raw.iter().all(|x| (0.0..=1.0).contains(x));
    let inside = on && within;
    let readout = match (status, within) {
        (Status::On, true) => now,
        (Status::On, false) => format!("{now}, past the legend's square"),
        _ => "this pixel's system has left the chart: drawn at the edge it left by".to_owned(),
    };
    Mark::At {
        at: raw.map(fraction),
        inside,
        readout,
    }
}
