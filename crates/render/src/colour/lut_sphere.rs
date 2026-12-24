//! The seamless colour-map sphere: a colour map laid round the shape sphere with no seam, the CPU twin of the shipped
//! node `map/colour_map_sphere` and the writer of its sites and swatches (`uniforms.colour_map.sites`,
//! `uniforms.colour_map.swatches`).
//!
//! It is the site blend ([`site_blend`]) at one setting: [`RING`] sites round the equator, site `i` at longitude
//! `2πi/RING` with the map's colour at `i/RING`, the map's last colour at the north pole and its first at the south,
//! weighted by the vMF law and averaged on the encoded sRGB. It never forms a longitude, so it is continuous everywhere.
//!
//! **What it reproduces.** Over [`SPAN`] of the equator the blend follows the map to within `lut_sphere_tolerance` in
//! OKLab.
// The plan is unclear here; chose to leave the rest of the circle out of the tolerance because every map offered has two
// different ends, which meet on the ring: the blend has to leave the map there to close the circle.

use ledger::constants::LUT_SPHERE_KAPPA;
use ledger::gen::numeric::float;

use crate::colour::site_blend::{Kernel, Preset, Space};
use crate::colour::sites::{self, Site};
use crate::colour::space::linear_to_oklab;
use crate::colour::{lut, swatch};
use crate::present::{self, Rgb};

/// The sites round the equator.
pub const RING: usize = 16;

/// The part of a map the equator reproduces: two sites clear of the closing step at each end.
pub const SPAN: [f64; 2] = [2.0 / RING as f64, (RING - 3) as f64 / RING as f64];

/// The maps, in the order the node's `colour_map` choice lists them. Twilight is not among them: its table's licence is
/// none of those the repository takes (`crates/ledger/data/lut/twilight.txt`).
pub const MAPS: [&str; 8] = [
    "viridis",
    "cividis",
    "plasma",
    "magma",
    "inferno",
    "coolwarm",
    "principia",
    "cubehelix",
];

/// The sites: the ring from longitude 0, then the north and the south pole.
pub fn ring_and_poles() -> Vec<Site> {
    let mut out = sites::ring(RING, 0.0, 0.0);
    out.extend([[0.0, 0.0, 1.0], [0.0, 0.0, -1.0]]);
    out
}

/// The colours of [`ring_and_poles`] under the map `sample`, a colour in linear RGB at a place in `[0, 1]`.
pub fn colours(sample: &dyn Fn(f64) -> Rgb) -> Vec<Rgb> {
    (0..RING)
        .map(|i| i as f64 / RING as f64)
        .chain([1.0, 0.0])
        .map(sample)
        .collect()
}

/// The sphere of the map `sample` at sharpness `kappa`, as a setting of the site blend.
pub fn sphere(sample: &dyn Fn(f64) -> Rgb, kappa: f64) -> Preset {
    Preset {
        kernel: Kernel::Vmf { kappa },
        space: Space::Rgb,
        sites: ring_and_poles(),
        colours: colours(sample)
            .into_iter()
            .map(linear_to_oklab)
            .collect::<Vec<swatch::Swatch>>(),
    }
}

/// The sphere of the shipped map `name` at the node's default sharpness; `None` for a map the node does not offer.
pub fn named(name: &str) -> Option<Preset> {
    MAPS.contains(&name).then(|| {
        sphere(
            &|t| lut::colour(name, t).unwrap_or([f64::NAN; 3]),
            LUT_SPHERE_KAPPA.number(),
        )
    })
}

/// Whether `uniforms.<param>.<word>` is a word of the node.
pub fn knows(param: &str, word: &str) -> bool {
    matches!((param, word), ("colour_map", "sites" | "swatches"))
}

/// The parameters the word reads, `None` where it is not the node's.
pub fn uses(param: &str, word: &str) -> Option<&'static [&'static str]> {
    knows(param, word).then_some(&["colour_map"])
}

/// The code of the word: `sites` the ring and the poles, `swatches` the chosen map's colours there, encoded sRGB, each
/// an array the node reads by index. `None` where it is not the node's.
pub fn word(
    value: &dyn Fn(&str) -> Option<Vec<f64>>,
    param: &str,
    word: &str,
) -> Option<Result<Option<String>, String>> {
    if !knows(param, word) {
        return None;
    }
    let array = |items: Vec<[f64; 3]>| {
        let text: Vec<String> = items
            .iter()
            .map(|c| format!("vec3<f32>({})", c.map(float).join(", ")))
            .collect();
        format!("array<vec3<f32>, {}>({})", items.len(), text.join(", "))
    };
    if word == "sites" {
        return Some(Ok(Some(array(ring_and_poles()))));
    }
    let name = value(param)
        .and_then(|v| v.first().copied())
        .and_then(|k| MAPS.get(k as usize));
    Some(match name {
        Some(name) => {
            let encoded = |t| {
                lut::colour(name, t)
                    .unwrap_or([f64::NAN; 3])
                    .map(present::linear_to_srgb)
            };
            Ok(Some(array(colours(&encoded))))
        }
        None => Err(format!("a colour map is one of {}", MAPS.join(", "))),
    })
}
