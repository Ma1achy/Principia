//! The overlay pass: the lines rasterised over a finished frame. It sits after the gamut clamp and before the
//! colour-vision simulation, so a line's colour is the clamped figure's neighbour, never clipped with it, and a
//! simulated figure shows its lines simulated too. The meshes carry the geometry; label text is the host's to draw.
//!
//! Frames are linear sRGB, rows from the top, `y` down, a pixel `(x, y)` covering `[x, x + 1) × [y, y + 1)`.

use super::draw::Drawing;
use super::polyline::Mesh;
use crate::display::cvd::{simulate, CvdMode};

/// A finished frame in linear sRGB.
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub size: [usize; 2],
    pub pixels: Vec<[f64; 3]>,
}

impl Frame {
    pub fn filled(size: [usize; 2], c: [f64; 3]) -> Self {
        Self {
            size,
            pixels: vec![c; size[0] * size[1]],
        }
    }
}

/// The gamut clamp: every channel into `[0, 1]`.
pub fn gamut_clamp(frame: &mut Frame) {
    for p in &mut frame.pixels {
        *p = p.map(|v| v.clamp(0.0, 1.0));
    }
}

/// The colour-vision simulation of every pixel, clamped as the display's last stage clamps.
pub fn simulate_frame(frame: &mut Frame, mode: CvdMode) {
    if mode == CvdMode::Off {
        return;
    }
    for p in &mut frame.pixels {
        *p = simulate(mode, *p).map(|v| v.clamp(0.0, 1.0));
    }
}

/// Samples per pixel side of the coverage.
const SIDE: usize = 4;

/// The fraction of each pixel the union of `mesh`'s triangles covers, over the frame's rows.
fn coverage(mesh: &Mesh, size: [usize; 2]) -> Vec<(usize, f64)> {
    let mut hits: std::collections::BTreeMap<usize, u32> = std::collections::BTreeMap::new();
    for t in &mesh.triangles {
        let v = t.map(|i| mesh.vertices[i as usize]);
        let (min, max) = v.iter().fold(
            ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]),
            |(lo, hi), p| {
                (
                    [lo[0].min(p[0]), lo[1].min(p[1])],
                    [hi[0].max(p[0]), hi[1].max(p[1])],
                )
            },
        );
        let x0 = min[0].floor().max(0.0) as usize;
        let y0 = min[1].floor().max(0.0) as usize;
        let x1 = (max[0].ceil().max(0.0) as usize).min(size[0]);
        let y1 = (max[1].ceil().max(0.0) as usize).min(size[1]);
        let area =
            (v[1][0] - v[0][0]) * (v[2][1] - v[0][1]) - (v[2][0] - v[0][0]) * (v[1][1] - v[0][1]);
        if area == 0.0 {
            continue;
        }
        for y in y0..y1 {
            for x in x0..x1 {
                let mut bits = 0u32;
                for j in 0..SIDE {
                    for i in 0..SIDE {
                        let p = [
                            x as f64 + (i as f64 + 0.5) / SIDE as f64,
                            y as f64 + (j as f64 + 0.5) / SIDE as f64,
                        ];
                        let edge = |a: [f64; 2], b: [f64; 2]| {
                            (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
                        };
                        let (e0, e1, e2) = (edge(v[0], v[1]), edge(v[1], v[2]), edge(v[2], v[0]));
                        let inside = if area > 0.0 {
                            e0 >= 0.0 && e1 >= 0.0 && e2 >= 0.0
                        } else {
                            e0 <= 0.0 && e1 <= 0.0 && e2 <= 0.0
                        };
                        if inside {
                            bits |= 1 << (j * SIDE + i);
                        }
                    }
                }
                if bits != 0 {
                    *hits.entry(y * size[0] + x).or_insert(0) |= bits;
                }
            }
        }
    }
    hits.into_iter()
        .map(|(k, b)| (k, f64::from(b.count_ones()) / (SIDE * SIDE) as f64))
        .collect()
}

/// The lines over `frame`: each item blended in draw order at its coverage times its opacity.
pub fn composite(frame: &mut Frame, drawing: &Drawing) {
    for item in &drawing.items {
        for (k, cov) in coverage(&item.mesh, frame.size) {
            let a = cov * item.opacity;
            let p = &mut frame.pixels[k];
            for (v, c) in p.iter_mut().zip(item.colour) {
                *v = *v * (1.0 - a) + c * a;
            }
        }
    }
}

/// The display's last stages on a stain's output: the gamut clamp, then the lines, then the colour-vision simulation.
/// With no drawing the frame is the clamp and the simulation alone, bit for bit.
pub fn finish(frame: &mut Frame, drawing: Option<&Drawing>, cvd: CvdMode) {
    gamut_clamp(frame);
    if let Some(d) = drawing {
        composite(frame, d);
    }
    simulate_frame(frame, cvd);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lines::draw::{build, Request};
    use crate::lines::ink::Flat;
    use crate::lines::model::{Dash, Ink, Library, LineRef, GRID};
    use crate::lines::polyline::Polyline;
    use validation::negative_control;

    fn request(opacity: f64) -> Request {
        let mut style = Library::default().resolve(&LineRef::named(GRID)).unwrap();
        style.dash = Dash::Solid;
        style.outline = None;
        style.ink = Ink::Fixed;
        style.stroke.colour = [0x00, 0x00, 0x00];
        style.stroke.width = 6.0;
        style.stroke.opacity = opacity;
        Request {
            line: Polyline::open(vec![[2.0, 8.0], [30.0, 8.0]]),
            style,
            label: None,
            text: None,
        }
    }

    fn draw(opacity: f64) -> Drawing {
        build(&[request(opacity)], &Flat([0.5; 3]), &|_, _| [1.0, 1.0])
    }

    /// The lines pass sits after the clamp and before the simulation. A pixel off the line is the same bits with lines
    /// on or off; a half-opaque line over an out-of-gamut pixel blends with the clamped pixel; under a
    /// colour-vision mode the line is simulated with the rest. `before_clamp` is the broken order.
    fn pass_order(before_clamp: bool) {
        let ground = [1.8, 0.2, 0.4];
        let mut off = Frame::filled([32, 16], ground);
        let mut on = off.clone();
        let drawing = draw(0.5);
        finish(&mut off, None, CvdMode::Off);
        if before_clamp {
            composite(&mut on, &drawing);
            gamut_clamp(&mut on);
            simulate_frame(&mut on, CvdMode::Off);
        } else {
            finish(&mut on, Some(&drawing), CvdMode::Off);
        }
        let (x, y) = (16, 8);
        let k = y * 32 + x;
        // After the clamp: the ground is [1, 0.2, 0.4]; a half-opaque black line over it is [0.5, 0.1, 0.2].
        let want = [0.5, 0.1, 0.2];
        for (c, w) in want.iter().enumerate() {
            assert!(
                (on.pixels[k][c] - w).abs() < 1e-12,
                "the line's blend clipped with the figure: {:?} not {:?}",
                on.pixels[k],
                want
            );
        }
        assert_eq!(on.pixels[0], off.pixels[0], "a pixel off the line changed");
        // Under deuteranopia the line pixel is the simulation of the blend, the same as the rest of the frame.
        let mut sim = Frame::filled([32, 16], ground);
        finish(&mut sim, Some(&drawing), CvdMode::Deuteranopia);
        let blended = simulate(CvdMode::Deuteranopia, want).map(|v| v.clamp(0.0, 1.0));
        for (got, want) in sim.pixels[k].iter().zip(blended) {
            assert!((got - want).abs() < 1e-12, "the line is not simulated");
        }
    }

    #[test]
    fn lines_pass() {
        pass_order(false);
    }

    negative_control!(
        lines_pass,
        "a pass placed before the gamut clamp clips the line's blend",
        expected = "the line's blend clipped",
        pass_order(true)
    );

    /// The trace's outline is drawn a tenth fainter than its line (the line's own opacity times 0.9), under it:
    /// `faint` is the wrong rule, an outline as opaque as the stroke.
    fn outline_opacity(faint: bool) {
        use crate::lines::model::TRACE;
        let mut style = Library::default().resolve(&LineRef::named(TRACE)).unwrap();
        style.stroke.opacity = 0.5;
        if !faint {
            style.outline.as_mut().unwrap().opacity = 1.0;
        }
        let request = Request {
            line: Polyline::open(vec![[2.0, 8.0], [30.0, 8.0]]),
            style,
            label: None,
            text: None,
        };
        let d = build(&[request], &Flat([0.5; 3]), &|_, _| [1.0, 1.0]);
        let opacities: Vec<f64> = d.items.iter().map(|i| i.opacity).collect();
        assert!(
            (opacities[0] - 0.45).abs() < 1e-12 && (opacities[1] - 0.5).abs() < 1e-12,
            "the outline's opacity: {opacities:?}"
        );
    }

    #[test]
    fn trace_outline_opacity() {
        outline_opacity(true);
    }

    negative_control!(
        trace_outline_opacity,
        "an outline as opaque as its stroke",
        expected = "the outline's opacity",
        outline_opacity(false)
    );
}
