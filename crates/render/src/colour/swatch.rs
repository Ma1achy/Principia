//! A site's colour is always a swatch, an OKLab colour `(L, a, b)` (colour_composition §1.1). The Full-OKLab and
//! Okabe–Ito hue tables of dd_colouring §3.2 are two preset swatch-sets, six swatches at one `(L, C)` and the tabulated
//! hues; the generators below make others (golden-angle, Okabe–Ito cycle, a gradient, a LUT sampled at `i/N`). The
//! result is the node's `colours` list, three numbers a swatch.

use ledger::constants::{HUE_WHEEL_C, HUE_WHEEL_L};

use crate::colour::space::{linear_to_oklab, srgb_to_oklab};
use crate::present::{golden_turns, Rgb, OKABE_ITO};

/// An OKLab colour `(L, a, b)`.
pub type Swatch = [f64; 3];

/// The preset swatch-sets' lightness and chroma: the hue wheel's, the largest chroma the sRGB gamut holds at every
/// hue at that lightness, less a margin. The plan is unclear here; chose the hue wheel's `(L, C)` because the colour map's
/// own defaults are not in the repository and §8 only gives the ranges (L ∈ [0.35, 0.90], C ∈ [0.05, 0.22]).
pub fn preset_lc() -> (f64, f64) {
    (HUE_WHEEL_L.number(), HUE_WHEEL_C.number())
}

/// The hue angles of the Full-OKLab table at `+x, −x, +y, −y, +z, −z`, in degrees (dd_colouring §3.2).
pub const FULL_OKLAB_HUES: [f64; 6] = [0.0, 180.0, 120.0, 300.0, 240.0, 60.0];

/// The hue angles of the Okabe–Ito colour-blind-safe table at the same six poles, in degrees.
pub const OKABE_ITO_HUES: [f64; 6] = [250.0, 70.0, 30.0, 210.0, 170.0, 350.0];

/// The swatch of lightness `l`, chroma `c` and hue `hue_deg` degrees: `(L, C cos θ, C sin θ)`.
pub fn from_lch(l: f64, c: f64, hue_deg: f64) -> Swatch {
    let h = hue_deg.to_radians();
    [l, c * libm::cos(h), c * libm::sin(h)]
}

/// The swatch-set of one lightness and chroma and the given hues.
pub fn hue_set(l: f64, c: f64, hues_deg: &[f64]) -> Vec<Swatch> {
    hues_deg.iter().map(|&h| from_lch(l, c, h)).collect()
}

/// The Full-OKLab preset swatch-set at `(l, c)`.
pub fn full_oklab(l: f64, c: f64) -> Vec<Swatch> {
    hue_set(l, c, &FULL_OKLAB_HUES)
}

/// The Okabe–Ito preset swatch-set at `(l, c)`.
pub fn okabe_ito(l: f64, c: f64) -> Vec<Swatch> {
    hue_set(l, c, &OKABE_ITO_HUES)
}

/// `n` swatches on the golden-angle hue `θ_i = 360°·frac(i·φ_g)` at `(l, c)`, so adjacent indices contrast.
pub fn golden_angle(n: usize, l: f64, c: f64) -> Vec<Swatch> {
    (0..n)
        .map(|i| from_lch(l, c, 360.0 * golden_turns(i as u32)))
        .collect()
}

/// `n` swatches cycling through the Okabe–Ito palette, in its published order.
pub fn oi_cycle(n: usize) -> Vec<Swatch> {
    (0..n)
        .map(|i| {
            let [r, g, b] = OKABE_ITO[i % OKABE_ITO.len()];
            srgb_to_oklab([r, g, b].map(|v| f64::from(v) / 255.0))
        })
        .collect()
}

/// `n` swatches from `a` to `b` in OKLab, the `i`th at `i/(n − 1)`.
pub fn gradient(a: Swatch, b: Swatch, n: usize) -> Vec<Swatch> {
    (0..n)
        .map(|i| {
            let t = if n > 1 {
                i as f64 / (n - 1) as f64
            } else {
                0.0
            };
            [0, 1, 2].map(|k| a[k] + t * (b[k] - a[k]))
        })
        .collect()
}

/// `n` swatches sampled from `lut` (a colour as linear RGB at a place in `[0, 1]`) at `i/n`: for a cyclic LUT the
/// last swatch is one step short of the first, so a ring of them closes without a repeat.
pub fn lut(sample: &dyn Fn(f64) -> Rgb, n: usize) -> Vec<Swatch> {
    (0..n)
        .map(|i| linear_to_oklab(sample(i as f64 / n as f64)))
        .collect()
}

/// A swatch-set flattened as the node's `colours` list holds it.
pub fn flat(set: &[Swatch]) -> Vec<f64> {
    set.iter().flatten().copied().collect()
}
