//! Smart ink (principia_lines.md §6): the ink of a line or label chosen against the figure under it.
//!
//! The figure under a vertex is averaged over a disc of `radius` px, its WCAG relative luminance compared in log
//! contrast against the tie point where the light and the dark ink give equal contrast, and the ink changes only where
//! the contrast favours the other ink by more than `hysteresis`. Don't compare the raw luminance with the tie point
//! vertex by vertex: on a mottled edge the ink then flips at every vertex.

use super::model::{SmartMode, Srgb8, DARK_INK, LIGHT_INK};
use super::polyline::Pt;
use crate::colour::space::{linear_to_oklab, oklab_to_linear, srgb_to_linear};

/// Linear sRGB.
pub type Linear = [f64; 3];

/// The figure under the lines: the linear colour at a point in base px.
pub trait Ground {
    fn linear(&self, p: Pt) -> Linear;
}

/// A ground of one colour.
pub struct Flat(pub Linear);

impl Ground for Flat {
    fn linear(&self, _: Pt) -> Linear {
        self.0
    }
}

/// A ground from a function of the point.
pub struct Func<F: Fn(Pt) -> Linear>(pub F);

impl<F: Fn(Pt) -> Linear> Ground for Func<F> {
    fn linear(&self, p: Pt) -> Linear {
        (self.0)(p)
    }
}

/// An 8-bit sRGB colour as linear sRGB.
pub fn to_linear(c: Srgb8) -> Linear {
    c.map(|v| srgb_to_linear(f64::from(v) / 255.0))
}

/// WCAG relative luminance of a linear colour.
pub fn luminance(c: Linear) -> f64 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

/// WCAG contrast ratio of two luminances.
pub fn contrast(a: f64, b: f64) -> f64 {
    let (hi, lo) = if a >= b { (a, b) } else { (b, a) };
    (hi + 0.05) / (lo + 0.05)
}

/// Which of the two inks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    Light,
    Dark,
}

impl Pick {
    /// The other ink: the outline's.
    pub fn opposite(self) -> Pick {
        match self {
            Pick::Light => Pick::Dark,
            Pick::Dark => Pick::Light,
        }
    }
}

/// The light ink's log contrast against a ground of luminance `y`, less the dark ink's: positive where the light ink
/// reads better, zero at the tie point.
pub fn favours_light(y: f64) -> f64 {
    let light = luminance(to_linear(LIGHT_INK));
    let dark = luminance(to_linear(DARK_INK));
    libm::log(contrast(light, y)) - libm::log(contrast(y, dark))
}

/// The luminance where the light and the dark ink give equal contrast.
pub fn tie_point() -> f64 {
    let light = luminance(to_linear(LIGHT_INK));
    let dark = luminance(to_linear(DARK_INK));
    libm::sqrt((light + 0.05) * (dark + 0.05)) - 0.05
}

/// The ink's state along a line: the current pick and the band the contrast must leave before it changes.
pub struct Chooser {
    hysteresis: f64,
    current: Option<Pick>,
}

impl Chooser {
    pub fn new(hysteresis: f64) -> Self {
        Self {
            hysteresis,
            current: None,
        }
    }

    /// The pick for a ground of luminance `y`, after the one before it.
    pub fn next(&mut self, y: f64) -> Pick {
        let d = favours_light(y);
        let pick = match self.current {
            None => {
                if d >= 0.0 {
                    Pick::Light
                } else {
                    Pick::Dark
                }
            }
            Some(Pick::Light) if d < -self.hysteresis => Pick::Dark,
            Some(Pick::Dark) if d > self.hysteresis => Pick::Light,
            Some(p) => p,
        };
        self.current = Some(pick);
        pick
    }
}

/// The ground's luminance averaged over the disc of `radius` around `p`: the centre and two rings of eight.
pub fn disc_luminance(ground: &dyn Ground, p: Pt, radius: f64) -> f64 {
    let mut sum = luminance(ground.linear(p));
    let mut n = 1.0;
    if radius > 0.0 {
        for (ring, offset) in [(0.5, 0.0), (1.0, core::f64::consts::PI / 8.0)] {
            for k in 0..8 {
                let a = offset + core::f64::consts::TAU * f64::from(k) / 8.0;
                let q = [
                    p[0] + radius * ring * libm::cos(a),
                    p[1] + radius * ring * libm::sin(a),
                ];
                sum += luminance(ground.linear(q));
                n += 1.0;
            }
        }
    }
    sum / n
}

/// The pick at each of `points`, in order along a line.
pub fn picks(ground: &dyn Ground, points: &[Pt], radius: f64, hysteresis: f64) -> Vec<Pick> {
    let mut chooser = Chooser::new(hysteresis);
    points
        .iter()
        .map(|p| chooser.next(disc_luminance(ground, *p, radius)))
        .collect()
}

/// The target contrast KeepHue moves the line's lightness to.
pub const KEEP_HUE_CONTRAST: f64 = 4.5;

/// The colour of `pick` for a line whose own colour is `base`, on a ground of luminance `y`. Light/dark are the two
/// fixed inks. KeepHue keeps `base`'s hue and chroma (the chroma reduced where the lightness leaves the gamut, the hue
/// untouched) and moves its OKLab lightness, toward light or dark as `pick` says, to the least change that reaches
/// [`KEEP_HUE_CONTRAST`], or as far as the gamut goes.
pub fn colour(pick: Pick, mode: SmartMode, base: Linear, y: f64) -> Linear {
    match mode {
        SmartMode::LightDark => to_linear(match pick {
            Pick::Light => LIGHT_INK,
            Pick::Dark => DARK_INK,
        }),
        SmartMode::KeepHue => keep_hue(pick, base, y),
    }
}

fn in_gamut(c: Linear) -> bool {
    c.iter().all(|v| (-1e-9..=1.0 + 1e-9).contains(v))
}

/// OKLab `(l, a·k, b·k)` as linear sRGB, `k` the largest chroma scale in `[0, 1]` that stays in gamut.
fn at_lightness(l: f64, a: f64, b: f64) -> Linear {
    let rgb = |k: f64| oklab_to_linear([l, a * k, b * k]);
    if in_gamut(rgb(1.0)) {
        return rgb(1.0);
    }
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..40 {
        let mid = 0.5 * (lo + hi);
        if in_gamut(rgb(mid)) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    rgb(lo).map(|v| v.clamp(0.0, 1.0))
}

fn keep_hue(pick: Pick, base: Linear, y: f64) -> Linear {
    let [l0, a, b] = linear_to_oklab(base);
    let reaches = |l: f64| contrast(luminance(at_lightness(l, a, b)), y) >= KEEP_HUE_CONTRAST;
    let end = match pick {
        Pick::Light => 1.0,
        Pick::Dark => 0.0,
    };
    // The base itself if it already reads on the ground on the pick's side of it.
    let l = if reaches(l0) && (luminance(base) > y) == (pick == Pick::Light) {
        l0
    } else if !reaches(end) {
        end
    } else {
        // Lightness against contrast is monotone along the pick's direction: bisect from the base toward the end.
        let (mut near, mut far) = (l0, end);
        if (pick == Pick::Light) != (l0 < end) {
            near = if pick == Pick::Light { 0.0 } else { 1.0 };
        }
        for _ in 0..50 {
            let mid = 0.5 * (near + far);
            if reaches(mid) {
                far = mid;
            } else {
                near = mid;
            }
        }
        far
    };
    at_lightness(l, a, b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::colour::space::oklab_to_oklch;
    use validation::negative_control;

    /// A strip of 400 px split at x = 200 into a dark ground and a light one, 600 px more of mottle that sits inside the
    /// hysteresis band around the tie point. The ink differs between the two sides, changes exactly once over the
    /// split, and does not change along the mottled strip.
    fn ink_checks(hysteresis: f64) {
        let tie = tie_point();
        assert!(
            (tie - 0.179).abs() < 0.003,
            "the tie point is {tie}, not 0.179"
        );
        let split = Func(|p: Pt| {
            if p[0] < 200.0 {
                [0.01; 3]
            } else if p[0] < 400.0 {
                [0.8; 3]
            } else {
                // Mottle: luminance alternates a little either side of the tie point every 3 px.
                let y = if (p[0] / 3.0) as i64 % 2 == 0 {
                    tie * 1.06
                } else {
                    tie * 0.94
                };
                [y; 3]
            }
        });
        let xs: Vec<Pt> = (0..1000).map(|k| [f64::from(k), 0.0]).collect();
        let p = picks(&split, &xs, 0.0, hysteresis);
        assert_eq!(p[10], Pick::Light, "the ink on the dark side");
        assert_eq!(p[300], Pick::Dark, "the ink on the light side differs");
        let changes = |a: usize, b: usize| p[a..b].windows(2).filter(|w| w[0] != w[1]).count();
        assert_eq!(changes(0, 400), 1, "the ink changed away from the split");
        assert!(
            changes(400, 1000) <= 1,
            "the ink flickers on the mottled strip: {} changes",
            changes(400, 1000)
        );
    }

    #[test]
    fn smart_ink() {
        ink_checks(0.12);
    }

    negative_control!(
        smart_ink,
        "hysteresis 0 flickers on a mottled strip",
        expected = "the ink flickers on the mottled strip",
        ink_checks(0.0)
    );

    /// KeepHue keeps the hue within 1° in OKLCH (as the linear output, not its 8-bit rounding), on dark and on light
    /// grounds, and reaches the target contrast; a version that moves the colour toward the fixed ink loses the hue.
    fn hue_kept(swap_to_fixed: bool) {
        let base = to_linear([0xD0, 0x60, 0x30]);
        let hue = |c: Linear| oklab_to_oklch(linear_to_oklab(c))[2].to_degrees();
        for y in [0.01, 0.05, 0.3, 0.7, 0.95] {
            let pick = Chooser::new(0.0).next(y);
            let c = if swap_to_fixed {
                colour(pick, SmartMode::LightDark, base, y)
            } else {
                colour(pick, SmartMode::KeepHue, base, y)
            };
            let mut d = (hue(c) - hue(base)).abs();
            d = d.min(360.0 - d);
            assert!(d <= 1.0, "the hue moved {d}° on a ground of luminance {y}");
            if !swap_to_fixed {
                let got = contrast(luminance(c), y);
                assert!(
                    got >= 4.4,
                    "KeepHue contrast {got} on a ground of luminance {y}"
                );
            }
        }
    }

    #[test]
    fn keep_hue() {
        hue_kept(false);
    }

    negative_control!(
        keep_hue,
        "the fixed inks are not the line's hue",
        expected = "the hue moved",
        hue_kept(true)
    );
}
