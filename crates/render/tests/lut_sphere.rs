//! The seamless colour-map sphere (`render::colour::lut_sphere`) and the maps it lays (`render::colour::lut`). The
//! criteria, written before the runs:
//!
//! - **lut_sphere_swatches**: the ring's colour `i` is the published table's at `i/16` and the poles its last and first,
//!   within 1e-12 in encoded sRGB, the table read here from its file.
//! - **lut_sphere_equator**: over `lut_sphere::SPAN` of the equator, 4096 longitudes, every map's sphere is within
//!   `lut_sphere_tolerance` of the map, an OKLab distance. The greatest deviation over the whole circle is printed beside
//!   it, not held to it.
//! - **lut_sphere_seamless**: two directions 1e-6 rad apart, across longitude 0 at 63 latitudes and across each pole at 64
//!   longitudes, differ by at most 1e-5 in OKLab.
//! - **lut_sphere_cyclic_map_closes**: for a cyclic table (twilight, read from the ledger), the step from the last site
//!   back to the first is no longer than the longest between two other neighbours.
//! - **cubehelix**: the formula agrees with matplotlib 3.8.0's `cubehelix(gamma=1, s=0.5, r=-1.5, h=1)` within 1e-12, and
//!   its OKLab lightness increases strictly over 4096 steps.
//! - **lut_sphere_node**: the node's map names, sharpness and code are this crate's `MAPS`, the register's sharpness and
//!   free of `atan`.

use ledger::constants::{LUT_SPHERE_KAPPA, LUT_SPHERE_TOLERANCE};
use render::assemble::{self, Kind, Occupant};
use render::colour::lut_sphere::{self, MAPS, RING, SPAN};
use render::colour::space::{linear_to_oklab, linear_to_srgb};
use render::colour::{lut, site_blend::Preset};
use render::present::{self, Rgb};
use validation::negative_control;

use std::f64::consts::{PI, TAU};

fn apart(a: Rgb, b: Rgb) -> f64 {
    let (a, b) = (linear_to_oklab(a), linear_to_oklab(b));
    (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>().sqrt()
}

fn at(name: &str, t: f64) -> Rgb {
    lut::colour(name, t).unwrap_or_else(|| panic!("{name} is no map"))
}

fn sphere(name: &str) -> Preset {
    lut_sphere::named(name).unwrap_or_else(|| panic!("{name} is not offered"))
}

/// The direction at longitude `lon` and polar angle `polar`.
fn direction(lon: f64, polar: f64) -> [f64; 3] {
    [
        polar.sin() * lon.cos(),
        polar.sin() * lon.sin(),
        polar.cos(),
    ]
}

// ── The swatches ─────────────────────────────────────────────────────────────────────────────────────────────────

/// The published table of `name`, encoded sRGB, from its file.
fn table(name: &str) -> Vec<Rgb> {
    let path = format!(
        "{}/../ledger/data/lut/{name}.txt",
        env!("CARGO_MANIFEST_DIR")
    );
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let scale = if matches!(name, "cividis" | "principia") {
        255.0
    } else {
        1.0
    };
    text.lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .map(|l| {
            let v: Vec<f64> = l
                .split_whitespace()
                .map(|x| x.parse::<f64>().expect("a number") / scale)
                .collect();
            [v[0], v[1], v[2]]
        })
        .collect()
}

fn check_swatches(taken: &dyn Fn(&str) -> Vec<Rgb>) {
    for name in MAPS.into_iter().filter(|n| *n != "cubehelix") {
        let stops = table(name);
        let last = (stops.len() - 1) as f64;
        let places = (0..RING).map(|i| i as f64 / RING as f64).chain([1.0, 0.0]);
        let got = taken(name);
        assert_eq!(got.len(), RING + 2, "{name}");
        for (t, g) in places.zip(got) {
            let k = ((t * last) as usize).min(stops.len() - 2);
            let f = t * last - k as f64;
            for c in 0..3 {
                let want = stops[k][c] * (1.0 - f) + stops[k + 1][c] * f;
                assert!(
                    (g[c] - want).abs() <= 1e-12,
                    "{name} at {t}: {g:?} is not the published table's"
                );
            }
        }
    }
}

fn encoded(name: &str) -> Vec<Rgb> {
    lut_sphere::colours(&|t| at(name, t).map(linear_to_srgb))
}

#[test]
fn lut_sphere_swatches_are_the_published_tables() {
    check_swatches(&encoded);
}

negative_control!(
    lut_sphere_swatches_are_the_published_tables,
    "the ring sampled at i/15, its last site the map's end",
    expected = "is not the published table's",
    check_swatches(&|name| {
        let mut c = encoded(name);
        for (i, c) in c.iter_mut().take(RING).enumerate() {
            *c = at(name, i as f64 / (RING - 1) as f64).map(linear_to_srgb);
        }
        c
    })
);

// ── The equator ──────────────────────────────────────────────────────────────────────────────────────────────────

fn check_equator(map: &dyn Fn(&str, f64) -> Rgb) {
    const N: usize = 4096;
    let tolerance = LUT_SPHERE_TOLERANCE.number();
    let mut over = Vec::new();
    for name in MAPS {
        let s = sphere(name);
        let (mut inside, mut whole) = (0.0_f64, 0.0_f64);
        for i in 0..N {
            let t = i as f64 / N as f64;
            let d = apart(s.colour(direction(TAU * t, PI / 2.0)), map(name, t));
            whole = whole.max(d);
            if (SPAN[0]..=SPAN[1]).contains(&t) {
                inside = inside.max(d);
            }
        }
        println!("{name}: {inside:.4} of {tolerance} over the span, {whole:.4} round the circle");
        if inside > tolerance {
            over.push(name);
        }
    }
    assert!(over.is_empty(), "past the tolerance: {over:?}");
}

#[test]
fn lut_sphere_equator_reproduces_each_map() {
    check_equator(&at);
}

negative_control!(
    lut_sphere_equator_reproduces_each_map,
    "every map run backwards",
    expected = "past the tolerance: [\"viridis\", \"cividis\", \"plasma\", \"magma\", \"inferno\", \"coolwarm\", \"principia\", \"cubehelix\"]",
    check_equator(&|name, t| at(name, 1.0 - t))
);

// ── No seam ──────────────────────────────────────────────────────────────────────────────────────────────────────

fn check_seamless(colour: &dyn Fn(&str, [f64; 3]) -> Rgb) {
    const GAP: f64 = 1e-6;
    for name in MAPS {
        let mut pairs = Vec::new();
        for i in 1..64 {
            let polar = PI * f64::from(i) / 64.0;
            pairs.push((direction(-GAP / 2.0, polar), direction(GAP / 2.0, polar)));
        }
        for i in 0..64 {
            let lon = TAU * f64::from(i) / 64.0;
            for pole in [GAP / 2.0, PI - GAP / 2.0] {
                pairs.push((direction(lon, pole), direction(lon + PI, pole)));
            }
        }
        let mut most = 0.0_f64;
        for (a, b) in pairs {
            most = most.max(apart(colour(name, a), colour(name, b)));
        }
        println!("{name}: {most:.2e} across the seam and the poles");
        assert!(most <= 1e-5, "{name} jumps by {most} across a seam");
    }
}

#[test]
fn lut_sphere_seamless_across_the_meridian_and_the_poles() {
    check_seamless(&|name, n| sphere(name).colour(n));
}

negative_control!(
    lut_sphere_seamless_across_the_meridian_and_the_poles,
    "the map looked up at the longitude",
    expected = "across a seam",
    check_seamless(&|name, n| at(name, n[1].atan2(n[0]).rem_euclid(TAU) / TAU))
);

fn check_closes(name: &str) {
    let ring: Vec<Rgb> = lut_sphere::colours(&|t| at(name, t))[..RING].to_vec();
    let step = |i: usize| apart(ring[i], ring[(i + 1) % RING]);
    let longest = (0..RING - 1).map(step).fold(0.0, f64::max);
    let closing = step(RING - 1);
    println!("{name}: closing step {closing:.4}, the longest other {longest:.4}");
    assert!(closing <= longest, "{name} does not close");
}

#[test]
fn lut_sphere_cyclic_map_closes_at_the_wrap() {
    check_closes("twilight");
}

negative_control!(
    lut_sphere_cyclic_map_closes_at_the_wrap,
    "a map with two ends",
    expected = "viridis does not close",
    check_closes("viridis")
);

// ── Cubehelix ────────────────────────────────────────────────────────────────────────────────────────────────────

/// matplotlib 3.8.0's `_cm.cubehelix(gamma=1.0, s=0.5, r=-1.5, h=1.0)`, run at each place.
const MATPLOTLIB: [(f64, Rgb); 9] = [
    (0.0, [0.0, 0.0, 0.0]),
    (
        0.1,
        [0.10173494393150478, 0.0826559685537949, 0.18829594127115468],
    ),
    (
        0.25,
        [0.08495437341005802, 0.3249959743713122, 0.2978719793916782],
    ),
    (
        0.4,
        [0.32927729263408284, 0.4762845556584382, 0.1837155549758328],
    ),
    (
        0.5,
        [0.6275106294070507, 0.47498353059550974, 0.28642297998219124],
    ),
    (
        0.65,
        [0.8332628656909606, 0.5418213019374452, 0.7304256250952594],
    ),
    (
        0.8,
        [0.7587183008012618, 0.7922069335474338, 0.9543861221913403],
    ),
    (
        0.95,
        [0.9079019581810926, 0.9718629180261564, 0.9475476770891387],
    ),
    (1.0, [1.0, 1.0, 1.0]),
];

fn check_cubehelix(helix: fn(f64) -> Rgb) {
    let mut last = f64::NEG_INFINITY;
    for i in 0..=4096 {
        let t = f64::from(i) / 4096.0;
        let l = linear_to_oklab(helix(t).map(present::srgb_to_linear))[0];
        assert!(l > last, "cubehelix's lightness does not increase at {t}");
        last = l;
    }
    for (t, want) in MATPLOTLIB {
        let got = helix(t);
        for k in 0..3 {
            assert!(
                (got[k] - want[k]).abs() <= 1e-12,
                "cubehelix at {t}: {got:?} is not matplotlib's {want:?}"
            );
        }
    }
}

#[test]
fn cubehelix_is_matplotlibs_and_its_lightness_increases() {
    check_cubehelix(lut::cubehelix);
}

negative_control!(
    cubehelix_is_matplotlibs_and_its_lightness_increases,
    "green and blue exchanged",
    expected = "cubehelix",
    check_cubehelix(|t| {
        let [r, g, b] = lut::cubehelix(t);
        [r, b, g]
    })
);

// ── The node ─────────────────────────────────────────────────────────────────────────────────────────────────────

const NODE: &str = "colour_map_sphere";

fn check_node(maps: &[&str], kappa: f64) {
    let d = assemble::declaration(Kind::Map, &Occupant::Named(NODE.into()))
        .unwrap_or_else(|e| panic!("{e}"));
    let choices: Vec<String> = maps.iter().map(|m| format!("\"{m}\"")).collect();
    let entry = render::registry::named(Kind::Map, NODE).unwrap_or_else(|e| panic!("{e}"));
    let listed = format!("// @control colour_map choice({}) ", choices.join(", "));
    assert!(
        entry.source.contains(&listed),
        "the node's choice is not {maps:?}"
    );
    let u = d
        .uniforms
        .iter()
        .find(|u| u.name == "sharpness")
        .expect("a sharpness");
    assert_eq!(u.default, [kappa], "the node's sharpness");
    let code = entry.source.lines().filter(|l| !l.starts_with("//"));
    assert!(!code.into_iter().any(|l| l.contains("atan")));
}

#[test]
fn lut_sphere_node_is_the_crates_maps_and_the_registers_sharpness() {
    check_node(&MAPS, LUT_SPHERE_KAPPA.number());
}

negative_control!(
    lut_sphere_node_is_the_crates_maps_and_the_registers_sharpness,
    "a sharpness that is not the register's",
    expected = "the node's sharpness",
    check_node(&MAPS, 2.0 * LUT_SPHERE_KAPPA.number())
);
