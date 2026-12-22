//! The map nodes that read their wire (`shaders/wgsl/frag/map/`): a colour ramp, a curve and bands of a number, a
//! palette and an index of a class, a hue wheel, channels, a plane site blend, an angle and a length of a vector, a
//! pattern on the sphere, and a colour's lightness and lightness range. Here are the words the first three write into their code
//! (`uniforms.compaction.place`, `uniforms.ramp.of`) and every node's CPU twin, in f64, step for step as its shader.
//!
//! The field ramp beside them reads a field off the sample by name; these take whatever is wired in, so a computed
//! value goes through the same curve and range as a field.

use ledger::gen::numeric::float;

use crate::colour::field_ramp::{Compaction, Lut, Polarity, Reads, GRADIENT_STOPS, RAMPS};
use crate::colour::{palette, space, stain_lib};
use crate::present::{self, Rgb};

/// The ramps of the colour ramp node, in the order its `ramp` parameter counts them: the field ramp's
/// ([`RAMPS`], the last the node's own gradient), then [`TABLES`].
pub fn ramps() -> Vec<&'static str> {
    RAMPS.iter().copied().chain(TABLES.map(|t| t.0)).collect()
}

/// The ramps held as a few stops, 8-bit sRGB, evenly spaced, mixed in linear RGB: samples of the published tables. The
/// `cubehelix`'s are computed ([`cubehelix`]).
// The plan is unclear here; chose at most 8 stops each, because that is what the shader library's `gradient` takes, and
// a 256-entry table a ramp would be written into every stain's code.
const TABLES: [(&str, &[u32]); 7] = [
    (
        "inferno",
        &[
            0x000004, 0x320a5e, 0x781b6c, 0xbb3754, 0xec6824, 0xfbb41a, 0xfcffa4,
        ],
    ),
    (
        "plasma",
        &[
            0x0d0887, 0x5302a3, 0x8b0aa5, 0xb83289, 0xdb5c68, 0xf48849, 0xfebd2a, 0xf0f921,
        ],
    ),
    (
        "cividis",
        &[
            0x00204c, 0x213d6b, 0x555b6c, 0x7b7a77, 0xa59c74, 0xd3c064, 0xffe945,
        ],
    ),
    (
        "turbo",
        &[
            0x30123b, 0x4675ed, 0x1bcfd4, 0x61fc6c, 0xd1e834, 0xfe9b2d, 0xd93806, 0x7a0402,
        ],
    ),
    ("ice", &[0x04060f, 0x16305e, 0x2f6fa3, 0x6fb3cf, 0xd4f0f4]),
    ("cubehelix", &[]),
    (
        "principia",
        &[
            0x060423, 0x121455, 0x0c416e, 0x167882, 0x3ca594, 0x82b980, 0xd2aa3c, 0xf0940a,
        ],
    ),
];

/// Green's cubehelix (2011) at `t`, encoded sRGB: start 0.5, −1.5 turns, hue 1, gamma 1.
fn cubehelix(t: f64) -> Rgb {
    let phi = std::f64::consts::TAU * (0.5 / 3.0 - 1.5 * t);
    let a = 0.5 * t * (1.0 - t);
    let (c, s) = (libm::cos(phi), libm::sin(phi));
    [
        t + a * (-0.14861 * c + 1.78277 * s),
        t + a * (-0.29227 * c - 0.90649 * s),
        t + a * 1.97294 * c,
    ]
    .map(|v| v.clamp(0.0, 1.0))
}

/// The table ramp `name`'s stops, `(offset, linear r, g, b)`.
fn table(name: &str) -> Option<Vec<[f64; 4]>> {
    let (_, hex) = TABLES.iter().find(|t| t.0 == name)?;
    let srgb: Vec<Rgb> = if hex.is_empty() {
        (0..stain_lib::MAX)
            .map(|i| cubehelix(i as f64 / (stain_lib::MAX - 1) as f64))
            .collect()
    } else {
        hex.iter()
            .map(|h| [16, 8, 0].map(|s| f64::from((h >> s) & 0xff) / 255.0))
            .collect()
    };
    let last = (srgb.len() - 1) as f64;
    Some(
        srgb.into_iter()
            .enumerate()
            .map(|(i, c)| {
                let [r, g, b] = c.map(present::srgb_to_linear);
                [i as f64 / last, r, g, b]
            })
            .collect(),
    )
}

/// The parameters the word `place` reads.
const PLACE: [&str; 7] = [
    "compaction",
    "scale",
    "range",
    "low_end",
    "high_end",
    "symmetric",
    "polarity",
];

/// Whether `uniforms.<param>.<word>` is a word of these nodes.
pub fn knows(param: &str, word: &str) -> bool {
    matches!(
        (param, word),
        ("compaction", "place" | "sentinel" | "measured") | ("ramp", "of")
    )
}

/// The parameters the word reads, `None` where it is not one of these nodes'.
pub fn uses(param: &str, word: &str) -> Option<&'static [&'static str]> {
    match (param, word) {
        ("compaction", "place") => Some(&PLACE),
        ("compaction", "sentinel") => Some(&["compaction"]),
        ("compaction", "measured") => Some(&["compaction", "low_end", "high_end"]),
        ("ramp", "of") => Some(&["ramp", "colours"]),
        _ => None,
    }
}

/// The compaction and polarity the parameters name, where `value` gives each one's value.
pub fn placing(value: &dyn Fn(&str) -> Option<Vec<f64>>) -> Result<(Compaction, Polarity), String> {
    let get = |name: &str| value(name).ok_or_else(|| format!("the node declares no `{name}`"));
    let one = |name: &str| -> Result<f64, String> {
        get(name)?
            .first()
            .copied()
            .ok_or_else(|| format!("`{name}` holds no value"))
    };
    let range = get("range")?;
    let compaction = Compaction::from_values(
        one("compaction")? as usize,
        [one("low_end")? as usize, one("high_end")? as usize],
        one("symmetric")? != 0.0,
        [
            range.first().copied().unwrap_or(0.0),
            range.get(1).copied().unwrap_or(1.0),
        ],
        one("scale")?,
    )?;
    let polarity = match one("polarity")? as usize {
        0 => Polarity::High,
        1 => Polarity::Low,
        _ => return Err("a polarity is high or low".into()),
    };
    Ok((compaction, polarity))
}

/// The code of the word `uniforms.<param>.<word>`, as [`crate::colour::field_ramp::word`] gives a field ramp's:
/// `compaction.place` the compaction of `v`, `compaction.sentinel` whether `v` is a value the curve has no place for,
/// `ramp.of` the colour at `t`. `None` where it is not one of these nodes'.
pub fn word(
    value: &dyn Fn(&str) -> Option<Vec<f64>>,
    param: &str,
    word: &str,
) -> Option<Result<Option<String>, String>> {
    let first = |name: &str| {
        value(name)
            .and_then(|v| v.first().copied())
            .ok_or_else(|| format!("the node declares no `{name}`"))
    };
    Some(match (param, word) {
        ("compaction", "place") => placing(value).map(|(c, p)| Some(p.wgsl(&c.wgsl("v")))),
        // Only the log curve has none below 0; clamped, it would read as the smallest.
        ("compaction", "sentinel") => first("compaction").map(|c| {
            let test = if c as usize == 1 { "v < 0.0" } else { "false" };
            Some(test.to_owned())
        }),
        ("compaction", "measured") => {
            placing(value).map(|(c, _)| (!c.uniforms().is_empty()).then(String::new))
        }
        ("ramp", "of") => first("ramp").and_then(|k| {
            let names = ramps();
            let name = names
                .get(k as usize)
                .ok_or_else(|| format!("a ramp is one of {}", names.join(", ")))?;
            Ok(Some(match table(name) {
                None if *name == "gradient" => {
                    format!("gradient{GRADIENT_STOPS}_at(uniforms.colours, t)")
                }
                None => format!("ramp_{name}(t)"),
                Some(stops) => {
                    let mut items: Vec<String> = stops
                        .iter()
                        .map(|s| format!("vec4<f32>({})", s.map(float).join(", ")))
                        .collect();
                    items.resize(stain_lib::MAX, "vec4<f32>()".to_owned());
                    format!(
                        "gradient(array<vec4<f32>, {}>({}), {}u, t)",
                        stain_lib::MAX,
                        items.join(", "),
                        stops.len()
                    )
                }
            }))
        }),
        _ => return None,
    })
}

// ── The CPU twins ─────────────────────────────────────────────────────────────────────────────────────────────────

/// Where `x` is placed in [0, 1], `None` where it draws as invalid: not finite, or below 0 on a log curve.
pub fn place(x: f64, compaction: &Compaction, polarity: Polarity, reads: Reads) -> Option<f64> {
    let sentinel = matches!(compaction, Compaction::Log { .. }) && x < 0.0;
    (x.is_finite() && !sentinel).then(|| polarity.apply(compaction.place_at(x, reads)))
}

/// The colour of the ramp `name` at `t`, linear RGB; `None` for the node's own gradient, whose stops are its own.
pub fn ramp(name: &str, t: f64) -> Option<Rgb> {
    match table(name) {
        Some(stops) => Some(stain_lib::gradient(&stops, t)),
        None => [
            Lut::Viridis,
            Lut::Magma,
            Lut::Twilight,
            Lut::Coolwarm,
            Lut::Grey,
        ]
        .into_iter()
        .find(|l| l.name() == name)
        .map(|l| l.colour(t)),
    }
}

/// Band `⌊t · n⌋` of `n` as a level: 0 the first, 1 the last.
pub fn band(t: f64, n: u32) -> f64 {
    let n = f64::from(n.max(1));
    libm::floor(t * n).min(n - 1.0) / (n - 1.0).max(1.0)
}

/// Class `k` of `n` as a value.
pub fn class_value(k: f64, n: u32) -> f64 {
    (k / (f64::from(n) - 1.0).max(1.0)).clamp(0.0, 1.0)
}

/// Class `k`'s swatch: of the generated index palette of `classes`, or of `swatches` where there are any, from the
/// first again past the last.
pub fn palette_colour(k: u32, classes: u32, swatches: &[Rgb]) -> Rgb {
    match swatches.len() {
        0 => palette::generated(k % classes.max(1), classes),
        n => swatches[k as usize % n],
    }
}

/// The hue wheel at the vector `v`: OKLCh at lightness `l`, chroma `c` at length 1 and past it.
pub fn hue_wheel(v: [f64; 2], l: f64, c: f64) -> Rgb {
    let r = libm::hypot(v[0], v[1]);
    let k = if r == 0.0 { 0.0 } else { c * r.min(1.0) / r };
    space::oklab_to_linear([l, v[0] * k, v[1] * k]).map(|x| x.clamp(0.0, 1.0))
}

/// The third channel's level, encoded sRGB.
const THIRD: f64 = 0.16;

/// The components of `v`, each stretched from `[lo, hi]` onto a channel: red and green, red and blue, or blue and green
/// for `pair` 0, 1 and 2.
pub fn channels(v: [f64; 2], lo: [f64; 2], hi: [f64; 2], pair: u32) -> Rgb {
    let t = stain_lib::remap_measured(v, lo, hi);
    match pair {
        1 => [t[0], THIRD, t[1]],
        2 => [THIRD, t[1], t[0]],
        _ => [t[0], t[1], THIRD],
    }
    .map(present::srgb_to_linear)
}

/// The angle of `v` from +x, [−π, π] onto [0, 1]; 0.5 for the zero vector.
pub fn angle_value(v: [f64; 2]) -> f64 {
    if v == [0.0, 0.0] {
        return 0.5;
    }
    let pi = std::f64::consts::PI;
    ((libm::atan2(v[1], v[0]) + pi) / (2.0 * pi)).clamp(0.0, 1.0)
}

/// The length of `v`, 1 at `full` and past it.
pub fn length_value(v: [f64; 2], full: f64) -> f64 {
    (libm::hypot(v[0], v[1]) / full).min(1.0)
}

/// The OKLab lightness of the linear colour `c`.
pub fn lightness_of(c: Rgb) -> f64 {
    space::linear_to_oklab(c)[0]
}

/// The linear colour `c` with its OKLab lightness kept between `lo` and `hi`, in either order; with `fade`, one below
/// the lower loses chroma in the ratio of its lightness to it.
pub fn lightness_range(c: Rgb, lo: f64, hi: f64, fade: bool) -> Rgb {
    let (lo, hi) = (lo.min(hi), lo.max(hi));
    let [l, a, b] = space::linear_to_oklab(c);
    let k = if fade && l < lo {
        l.max(0.0) / lo.max(1e-6)
    } else {
        1.0
    };
    space::oklab_to_linear([l.max(lo).min(hi), a * k, b * k]).map(|x| x.clamp(0.0, 1.0))
}

/// The spherical harmonic `k` of the sphere pattern's list, up to a scale.
fn harmonic(k: u32, [x, y, z]: [f64; 3]) -> f64 {
    let (xx, yy, zz) = (x * x, y * y, z * z);
    match k {
        0 => 0.4886 * z,
        1 => 1.0926 * x * y,
        2 => 1.0926 * y * z,
        3 => 0.3154 * (2.0 * zz - xx - yy),
        4 => 1.0926 * x * z,
        5 => 0.5463 * (xx - yy),
        6 => 0.373 * z * (2.0 * zz - 3.0 * (xx + yy)),
        7 => 1.445 * (xx - yy) * z,
        _ => 0.59 * x * (xx - 3.0 * yy),
    }
}

/// The noise's value at a lattice point, in [0, 1).
fn lattice(p: [i32; 3]) -> f64 {
    let [x, y, z] = p.map(|v| v as u32);
    let mut h =
        x.wrapping_mul(0x8da6_b343) ^ y.wrapping_mul(0xd816_3841) ^ z.wrapping_mul(0xcb1a_b31f);
    h = (h ^ (h >> 15)).wrapping_mul(0x2c1b_3c6d);
    h = (h ^ (h >> 12)).wrapping_mul(0x297a_2d39);
    f64::from((h ^ (h >> 15)) >> 8) / 16_777_216.0
}

fn noise(p: [f64; 3]) -> f64 {
    let i = p.map(|v| libm::floor(v) as i32);
    let s = p.map(|v| {
        let f = v - libm::floor(v);
        f * f * (3.0 - 2.0 * f)
    });
    let mix = |a: f64, b: f64, t: f64| a + (b - a) * t;
    let x = |y: i32, z: i32| {
        let at = |x: i32| lattice([i[0] + x, i[1] + y, i[2] + z]);
        mix(at(0), at(1), s[0])
    };
    mix(
        mix(x(0, 0), x(1, 0), s[1]),
        mix(x(0, 1), x(1, 1), s[1]),
        s[2],
    )
}

/// The direction's polar angle over π and its azimuth from −x in turns, at a pole half a turn.
pub fn polar_azimuth(n: [f64; 3]) -> [f64; 2] {
    let theta = libm::atan2(libm::hypot(n[0], n[1]), n[2]) / std::f64::consts::PI;
    let phi = if n[0] == 0.0 && n[1] == 0.0 {
        0.5
    } else {
        libm::atan2(n[1], n[0]) / std::f64::consts::TAU + 0.5
    };
    [theta, phi]
}

/// The sphere pattern `pattern`, in its control's order, at the direction `n`.
pub fn sphere_pattern(pattern: u32, frequency: u32, harmonic_at: u32, n: [f64; 3]) -> f64 {
    let f = f64::from(frequency);
    let [theta, phi] = polar_azimuth(n);
    let odd = |k: f64| k.rem_euclid(2.0);
    let (lat, lon) = (libm::floor(theta * f), libm::floor(phi * f));
    match pattern {
        0 => (0.5 * (n[2] + 1.0)).clamp(0.0, 1.0),
        1 => theta,
        2 => (phi + 0.5).fract(),
        3 => odd(lat + lon),
        4 => odd(lat),
        5 => odd(lon),
        6 => (harmonic(harmonic_at, n) / 2.8 + 0.5).clamp(0.0, 1.0),
        7 => {
            let g = 0.6 * f;
            let w = |x: f64| libm::sin(std::f64::consts::TAU * g * x);
            let sum = w(n[0]) + w(0.5 * n[0] + 0.866 * n[1]) + w(0.5 * n[0] - 0.866 * n[1]);
            (sum / 6.0 + 0.5).clamp(0.0, 1.0)
        }
        _ => {
            let octaves = [1.0, 2.0, 4.0, 8.0];
            let sum: f64 = octaves
                .iter()
                .map(|o| noise(n.map(|v| 1.6 * f * o * v)) / o)
                .sum();
            sum / 1.875
        }
    }
}
