//! The three bodies on a square pane, shared by the Inspector's pane 1 (the IC as edited) and pane 2 (its canonical
//! representative): the fit of the figure into the pane, and what both panes always draw, with no toggle: the triangle,
//! the Jacobi frame (`ρ` from body 1 to body 2, `λ` from their centre of mass to body 3), the interior angle at each
//! vertex, and the centre of mass, labelled.
//!
//! **The fit.** [`Frame::fit`] finds the world square holding the positions, a little larger, and an arrow length
//! per unit of the drawn vector (a velocity on pane 1, a momentum on pane 2) so the longest arrow is [`ARROW_REACH`] of
//! the half-extent; [`Canvas`] puts that square onto the pane, the positions filling [`FILL`] of it so the arrows and
//! the discs have room. A figure at 10⁴ times the size or 10⁻⁴ is drawn the same size.
//!
//! **Disc radius** is the cube root of the mass ([`disc_radii`]): the largest body's disc is [`DISC_MAX`] points
//! across, the others scaled by `∛(m / m_max)`.

use eframe::egui::{vec2, Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke};
use engine::contract::display;

use crate::explore::trajectory::{fit, on_square};

/// The largest body's disc radius, in points.
pub const DISC_MAX: f32 = 11.0;
/// The smallest a disc is drawn, so a body 10⁵ times lighter than the heaviest is still there to grab.
pub const DISC_MIN: f32 = 3.0;
/// The share of the pane's half-width the fitted positions fill: the rest holds the arrows and the discs.
pub const FILL: f64 = 0.5;
/// The longest arrow, as a share of the fitted half-extent.
pub const ARROW_REACH: f64 = 0.7;
/// The `ρ` segment's colour.
pub const RHO_COLOUR: Color32 = Color32::from_rgb(192, 85, 47);
/// The `λ` segment's colour.
pub const LAMBDA_COLOUR: Color32 = Color32::from_rgb(62, 92, 138);

/// The discs' radii, in points, for the masses `m`: `∝ ∛m`, the largest [`DISC_MAX`], none under [`DISC_MIN`] (the
/// floor leaves the ratio alone until two masses are over `(DISC_MAX / DISC_MIN)³ ≈ 49` apart).
pub fn disc_radii(m: [f64; 3]) -> [f32; 3] {
    let top = m.iter().copied().fold(f64::MIN_POSITIVE, f64::max);
    m.map(|m| ((DISC_MAX as f64 * libm::cbrt((m / top).max(0.0))) as f32).max(DISC_MIN))
}

/// What of the pane scales with the figure: where its positions sit and how long its arrows are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    /// The world point at the pane's centre.
    pub centre: [f64; 2],
    /// The world half-extent of the fitted square.
    pub half: f64,
    /// World length of an arrow per unit of the drawn vector.
    pub arrow: f64,
}

impl Frame {
    /// The frame that fits `points` (a square about their bounds, a little larger; the unit square about a lone point)
    /// with the longest of `vectors` at [`ARROW_REACH`] of its half-extent. Vectors all at rest are drawn as if the
    /// longest were the speed the three would orbit at in the canonical gauge, `Σm = 1`, `I = 1`, so a handle is still
    /// there to pull.
    pub fn fit_points(points: &[[f64; 2]], vectors: &[[f64; 2]]) -> Self {
        let [x0, y0, x1, y1] = fit(&[points.to_vec()]);
        let half = (x1 - x0) / 2.0;
        let longest = vectors
            .iter()
            .map(|v| libm::hypot(v[0], v[1]))
            .fold(0.0, f64::max);
        let rest = libm::sqrt(1.0 / (2.0 * half));
        Self {
            centre: [(x0 + x1) / 2.0, (y0 + y1) / 2.0],
            half,
            arrow: ARROW_REACH * half / longest.max(rest),
        }
    }

    /// The frame of the bodies `r` with the vectors drawn from them.
    pub fn fit(r: &[[f64; 2]; 3], vectors: &[[f64; 2]; 3]) -> Self {
        Self::fit_points(r, vectors)
    }
}

/// The pane's map between the world and its square `rect`: the frame's square onto `[−1, 1]²`, the positions filling
/// [`FILL`] of it.
#[derive(Clone, Copy, Debug)]
pub struct Canvas {
    /// The pane.
    pub rect: Rect,
    /// The fit.
    pub frame: Frame,
}

impl Canvas {
    /// Where the world point `p` is drawn.
    pub fn to(&self, p: [f64; 2]) -> Pos2 {
        let x = (p[0] - self.frame.centre[0]) / self.frame.half;
        let y = (p[1] - self.frame.centre[1]) / self.frame.half;
        on_square(self.rect, [x * FILL, y * FILL])
    }

    /// The world point drawn at `at`: [`Canvas::to`] undone.
    pub fn from(&self, at: Pos2) -> [f64; 2] {
        let r = (self.rect.width().min(self.rect.height()) / 2.0) as f64;
        let c = self.rect.center();
        let x = (at.x - c.x) as f64 / r / FILL;
        let y = (-(at.y - c.y) as f64 / r) / FILL;
        [
            self.frame.centre[0] + x * self.frame.half,
            self.frame.centre[1] + y * self.frame.half,
        ]
    }

    /// Where an arrow of `v` from the world point `p` ends.
    pub fn reach(&self, p: [f64; 2], v: [f64; 2]) -> Pos2 {
        self.to([
            p[0] + self.frame.arrow * v[0],
            p[1] + self.frame.arrow * v[1],
        ])
    }
}

/// The interior angle at each vertex of the triangle `r`, in degrees: `angles[k]` is at body `k`, between the sides to
/// the other two; 0 where a vertex coincides with another.
pub fn vertex_angles(r: &[[f64; 2]; 3]) -> [f64; 3] {
    std::array::from_fn(|k| {
        let (a, b) = (r[(k + 1) % 3], r[(k + 2) % 3]);
        let u = [a[0] - r[k][0], a[1] - r[k][1]];
        let v = [b[0] - r[k][0], b[1] - r[k][1]];
        let cross = u[0] * v[1] - u[1] * v[0];
        let dot = u[0] * v[0] + u[1] * v[1];
        libm::atan2(cross.abs(), dot).to_degrees()
    })
}

/// The Jacobi frame of the figure: `ρ` from body 1 to body 2 as `[from, to]`, and `λ` from the centre of mass of
/// bodies 1 and 2 to body 3.
pub fn jacobi_segments(m: [f64; 3], r: &[[f64; 2]; 3]) -> [[[f64; 2]; 2]; 2] {
    let m01 = m[0] + m[1];
    let pair = [0, 1].map(|c| (m[0] * r[0][c] + m[1] * r[1][c]) / m01);
    [[r[0], r[1]], [pair, r[2]]]
}

/// Draws the triangle, the Jacobi frame, the vertex angles and the labelled centre of mass of the bodies `r` of masses
/// `m` on `canvas`. The discs, the numbers and the arrows are each pane's own.
pub fn draw_figure(
    painter: &Painter,
    canvas: &Canvas,
    m: [f64; 3],
    r: &[[f64; 2]; 3],
    weak: Color32,
) {
    let at = r.map(|p| canvas.to(p));
    for k in 0..3 {
        painter.line_segment([at[k], at[(k + 1) % 3]], Stroke::new(1.0, weak));
    }
    let [rho, lambda] = jacobi_segments(m, r);
    for (segment, colour, name) in [(rho, RHO_COLOUR, "ρ"), (lambda, LAMBDA_COLOUR, "λ")] {
        let (a, b) = (canvas.to(segment[0]), canvas.to(segment[1]));
        let colour = colour.gamma_multiply(0.6);
        painter.line_segment([a, b], Stroke::new(1.5, colour));
        painter.text(
            a + (b - a) * 0.5 + vec2(4.0, -4.0),
            Align2::LEFT_BOTTOM,
            name,
            FontId::monospace(9.0),
            colour,
        );
    }
    let angles = vertex_angles(r);
    for k in 0..3 {
        let (p, a, b) = (at[k], at[(k + 1) % 3], at[(k + 2) % 3]);
        let (ua, ub) = (a - p, b - p);
        if ua.length() < 1.0 || ub.length() < 1.0 {
            continue;
        }
        let (a0, a1) = (
            libm::atan2(ua.y as f64, ua.x as f64),
            libm::atan2(ub.y as f64, ub.x as f64),
        );
        // The shorter way round: the interior angle is under 180°.
        let tau = std::f64::consts::TAU;
        let mut sweep = (a1 - a0).rem_euclid(tau);
        if sweep > tau / 2.0 {
            sweep -= tau;
        }
        let on = |angle: f64, radius: f64| {
            let (s, c) = libm::sincos(angle);
            p + vec2((radius * c) as f32, (radius * s) as f32)
        };
        let arc: Vec<Pos2> = (0..=8)
            .map(|i| on(a0 + sweep * i as f64 / 8.0, 13.0))
            .collect();
        painter.add(Shape::line(arc, Stroke::new(1.0, weak)));
        painter.text(
            on(a0 + sweep / 2.0, 27.0),
            Align2::CENTER_CENTER,
            format!("{:.0}°", angles[k]),
            FontId::monospace(8.0),
            weak,
        );
    }
    let total: f64 = m.iter().sum();
    let com = [0, 1].map(|c| (0..3).map(|k| m[k] * r[k][c]).sum::<f64>() / total);
    draw_com(painter, canvas.to(com), weak);
}

/// The centre of mass's cross at `c`, labelled.
pub fn draw_com(painter: &Painter, c: Pos2, colour: Color32) {
    let cross = 4.0;
    painter.line_segment(
        [c - vec2(cross, 0.0), c + vec2(cross, 0.0)],
        Stroke::new(1.0, colour),
    );
    painter.line_segment(
        [c - vec2(0.0, cross), c + vec2(0.0, cross)],
        Stroke::new(1.0, colour),
    );
    painter.text(
        c + vec2(5.0, 5.0),
        Align2::LEFT_TOP,
        "CoM",
        FontId::monospace(8.0),
        colour,
    );
}

/// A disc for body `k` at `at`, filled in `colour`, numbered.
pub fn draw_disc(painter: &Painter, at: Pos2, radius: f32, colour: Color32, k: usize) {
    painter.circle_filled(at, radius, colour);
    painter.text(
        at,
        Align2::CENTER_CENTER,
        display::body_numbers()[k],
        FontId::monospace(9.0),
        Color32::BLACK,
    );
}
