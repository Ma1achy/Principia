//! The CPU twin of `shaders/wgsl/lib/stain_lib.wgsl`, the functions a stain graph's generated code calls by name, in f64.
//! Each wraps what already exists here: the compactions are [`Compaction::place`], the site blend
//! [`site_blend::weights`] and [`site_blend::mean`], the colour maps [`space`]. What is new is the arithmetic of the
//! gradient and the monotone cubic, written as the shader writes it, step for step.

use crate::colour::field_ramp::Compaction;
use crate::colour::site_blend::{self, Kernel, Space};
use crate::colour::space;
use crate::present;

/// The library's WGSL, placed after the palettes at assembly.
pub const WGSL: &str = include_str!("../../shaders/wgsl/lib/stain_lib.wgsl");

/// The most sites, stops and points a call takes.
pub const MAX: usize = 8;
pub const MAX_SITES: usize = 12;

/// The invalid colour, linear: [`present::present_invalid`].
pub fn invalid_colour_default() -> [f64; 3] {
    present::present_invalid()
}

/// The invalid colour, or `colour` where the node overrides it.
pub fn invalid_colour(override_on: bool, colour: [f64; 3]) -> [f64; 3] {
    if override_on {
        colour
    } else {
        invalid_colour_default()
    }
}

/// The five compaction curves, in the order of the shader's `stain_compact_*`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Curve {
    Lin,
    Log,
    Cyclic,
    Diverging,
    Flag,
}

/// `stain_compact_<curve>(x, lo, hi, scale)` for a finite `x`.
pub fn compact(curve: Curve, x: f64, lo: f64, hi: f64, scale: f64) -> f64 {
    match curve {
        Curve::Lin => Compaction::Lin { lo, hi },
        Curve::Log => Compaction::Log { eps: scale },
        Curve::Cyclic => Compaction::Cyclic { period: scale },
        Curve::Diverging => Compaction::Diverging { x0: scale },
        Curve::Flag => Compaction::Flag,
    }
    .place(x)
}

/// `gradient(stops, count, t)`: stops `(offset, r, g, b)` sorted by offset, mixed in linear RGB, clamped at the ends.
pub fn gradient(stops: &[[f64; 4]], t: f64) -> [f64; 3] {
    let at = |s: &[f64; 4]| [s[1], s[2], s[3]];
    let n = stops.len().clamp(1, MAX);
    if t <= stops[0][0] {
        return at(&stops[0]);
    }
    for i in 0..n - 1 {
        if t <= stops[i + 1][0] {
            let span = stops[i + 1][0] - stops[i][0];
            let f = (t - stops[i][0]) / if span == 0.0 { 1.0 } else { span };
            let (a, b) = (at(&stops[i]), at(&stops[i + 1]));
            return [0, 1, 2].map(|c| a[c] + (b[c] - a[c]) * f);
        }
    }
    at(&stops[n - 1])
}

/// `monotone_cubic(points, count, t)`: the Fritsch–Carlson cubic through `points` sorted by x, clamped to [0, 1].
pub fn monotone_cubic(points: &[[f64; 2]], t: f64) -> f64 {
    let n = points.len().clamp(1, MAX);
    if n == 1 || t <= points[0][0] {
        return points[0][1];
    }
    if t >= points[n - 1][0] {
        return points[n - 1][1];
    }
    let mut d = [0.0; MAX];
    let mut m = [0.0; MAX];
    let mut k = [0.0; MAX];
    for i in 0..n - 1 {
        let dx = points[i + 1][0] - points[i][0];
        d[i] = if dx == 0.0 { 1e-6 } else { dx };
        m[i] = (points[i + 1][1] - points[i][1]) / d[i];
    }
    k[0] = m[0];
    for i in 1..n - 1 {
        k[i] = if m[i - 1] * m[i] <= 0.0 {
            0.0
        } else {
            (m[i - 1] + m[i]) * 0.5
        };
    }
    k[n - 1] = m[n - 2];
    for i in 0..n - 1 {
        if m[i] == 0.0 {
            k[i] = 0.0;
            k[i + 1] = 0.0;
            continue;
        }
        let (a, b) = (k[i] / m[i], k[i + 1] / m[i]);
        let h = libm::sqrt(a * a + b * b);
        if h > 3.0 {
            k[i] = 3.0 / h * a * m[i];
            k[i + 1] = 3.0 / h * b * m[i];
        }
    }
    let mut seg = 0;
    while seg < n - 2 && t > points[seg + 1][0] {
        seg += 1;
    }
    let h = d[seg];
    let s = (t - points[seg][0]) / h;
    let (s2, s3) = (s * s, s * s * s);
    let y = (2.0 * s3 - 3.0 * s2 + 1.0) * points[seg][1]
        + (s3 - 2.0 * s2 + s) * h * k[seg]
        + (-2.0 * s3 + 3.0 * s2) * points[seg + 1][1]
        + (s3 - s2) * h * k[seg + 1];
    y.clamp(0.0, 1.0)
}

/// `remap_measured(x, lo, hi)`.
pub fn remap_measured(x: [f64; 2], lo: [f64; 2], hi: [f64; 2]) -> [f64; 2] {
    [0, 1].map(|c| present::range_norm(x[c], lo[c], hi[c], false, [0.0, 0.0]))
}

fn encode_clamped(lab: [f64; 3]) -> [f64; 3] {
    space::oklab_to_linear(lab).map(|c| space::linear_to_srgb(c.clamp(0.0, 1.0)))
}

/// `oklch_to_srgb(l, c, h)`, the hue in radians.
pub fn oklch_to_srgb(l: f64, c: f64, h: f64) -> [f64; 3] {
    encode_clamped(space::oklch_to_oklab([l, c, h]))
}

/// `lightness(c)` of an encoded sRGB colour.
pub fn lightness(c: [f64; 3]) -> f64 {
    space::srgb_to_oklab(c)[0]
}

/// `with_lightness(c, l)` of an encoded sRGB colour.
pub fn with_lightness(c: [f64; 3], l: f64) -> [f64; 3] {
    let lab = space::srgb_to_oklab(c);
    encode_clamped([l, lab[1], lab[2]])
}

/// The five site-blend kernels, in the order of the shader's `KERNEL_*`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SiteKernel {
    Smooth,
    Top2,
    Top3,
    Nearest,
    Top4,
    Top6,
}

impl SiteKernel {
    /// The shader's `KERNEL_*` value.
    pub fn code(self) -> u32 {
        self as u32
    }

    fn kernel(self, sharpness: f64) -> Kernel {
        let top = |k| Kernel::TopK { k, ks: sharpness };
        match self {
            SiteKernel::Smooth => Kernel::Vmf { kappa: sharpness },
            SiteKernel::Top2 => top(2),
            SiteKernel::Top3 => top(3),
            SiteKernel::Nearest => Kernel::Nearest,
            SiteKernel::Top4 => top(4),
            SiteKernel::Top6 => top(6),
        }
    }
}

/// The shader's `SPACE_*` value.
pub fn space_code(space: Space) -> u32 {
    space as u32
}

/// `site_blend_s2`: the weights of `d_i = n · p_i`, the mean of the OKLab `colours` as linear RGB.
pub fn site_blend_s2(
    n: [f64; 3],
    sites: &[[f64; 3]],
    colours: &[[f64; 3]],
    sharpness: f64,
    kernel: SiteKernel,
    space: Space,
) -> [f64; 3] {
    let d: Vec<f64> = sites
        .iter()
        .map(|p| p[0] * n[0] + p[1] * n[1] + p[2] * n[2])
        .collect();
    site_blend::mean(
        space,
        &site_blend::weights(kernel.kernel(sharpness), &d),
        colours,
    )
}

/// `site_blend_2d`: the weights of `d_i = −|x − p_i|²`, the mean of the OKLab `colours` as linear RGB.
pub fn site_blend_2d(
    x: [f64; 2],
    sites: &[[f64; 2]],
    colours: &[[f64; 3]],
    sharpness: f64,
    kernel: SiteKernel,
    space: Space,
) -> [f64; 3] {
    let d: Vec<f64> = sites
        .iter()
        .map(|p| -((x[0] - p[0]).powi(2) + (x[1] - p[1]).powi(2)))
        .collect();
    site_blend::mean(
        space,
        &site_blend::weights(kernel.kernel(sharpness), &d),
        colours,
    )
}
