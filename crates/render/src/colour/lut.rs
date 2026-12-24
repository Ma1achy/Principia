//! The published colour maps as tables, and Green's cubehelix as its formula, read on the CPU: what a node samples into
//! a few stops ([`super::map_modes`]) or swatches ([`super::lut_sphere`]). Each table is one file of
//! `crates/ledger/data/lut/`, its source and licence at its head. The ramps the shader holds whole (viridis, magma,
//! twilight, cool-warm) are the prelude's, `present::ramp_*`.
// The other tables stay out of the ledger's `luts()`: that would write 256 stops of each into every stain's shader.

use crate::colour::field_ramp::Lut;
use crate::present::{self, Rgb};

/// The tables only the CPU reads: a name, its file, and the scale of a component.
const TABLES: [(&str, &str, f64); 4] = [
    (
        "inferno",
        include_str!("../../../ledger/data/lut/inferno.txt"),
        1.0,
    ),
    (
        "plasma",
        include_str!("../../../ledger/data/lut/plasma.txt"),
        1.0,
    ),
    (
        "cividis",
        include_str!("../../../ledger/data/lut/cividis.txt"),
        255.0,
    ),
    (
        "principia",
        include_str!("../../../ledger/data/lut/principia.txt"),
        255.0,
    ),
];

/// The stops of the table `name`, encoded sRGB in `[0, 1]`; a number that does not parse reads as NaN, so no stop is
/// dropped silently. `None` for a name that is no table of [`TABLES`].
pub fn stops(name: &str) -> Option<Vec<Rgb>> {
    let (_, data, scale) = TABLES.iter().find(|t| t.0 == name)?;
    Some(
        data.lines()
            .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
            .map(|l| {
                let mut it = l.split_whitespace().map(|x| x.parse().unwrap_or(f64::NAN));
                [0; 3].map(|_| it.next().unwrap_or(f64::NAN) / scale)
            })
            .collect(),
    )
}

/// Green's cubehelix (2011) at `t`, encoded sRGB clamped to the gamut: `φ = 2π(s/3 − λt)`, `a = h·t(1 − t)/2` with
/// `s = 0.5`, `λ = 1.5`, `h = 1`, gamma 1.
pub fn cubehelix(t: f64) -> Rgb {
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

/// The colour of the map `name` at `t` in `[0, 1]`, linear RGB: a table interpolated in encoded sRGB, as
/// [`present::ramp`] does, or the cubehelix's formula. `None` for a name that is neither.
pub fn colour(name: &str, t: f64) -> Option<Rgb> {
    if name == "cubehelix" {
        return Some(cubehelix(t.clamp(0.0, 1.0)).map(present::srgb_to_linear));
    }
    if let Some(stops) = stops(name) {
        return Some(present::ramp(&stops, t));
    }
    [Lut::Viridis, Lut::Magma, Lut::Twilight, Lut::Coolwarm]
        .into_iter()
        .find(|l| l.name() == name)
        .map(|l| l.colour(t))
}
