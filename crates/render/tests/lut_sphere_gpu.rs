//! The colour-map sphere drawn against its CPU twin (`render::colour::lut_sphere`). The criteria, written before the runs:
//!
//! - **The twin.** For every map, over the sites, the wrap, the poles and directions between, each linear channel of the
//!   drawn node is within 5e-4 of the twin's, the site blend's own agreement.
//! - **No direction.** A direction with a component that is not finite draws the invalid colour within 1e-6.

use super::site_blend::gpu::draw;
use render::assemble::Kind;
use render::colour::lut_sphere::{self, MAPS};
use render::present::Rgb;
use validation::gpu::GpuHarness;
use validation::negative_control;

const NODE: &str = "colour_map_sphere";
const DEFAULT_MAP: &str = "@uniform colour_map: u32 = 0 ";

/// The shipped node with map `k` chosen.
fn node(k: usize) -> String {
    let text = &render::registry::named(Kind::Map, NODE)
        .unwrap_or_else(|e| panic!("{e}"))
        .source;
    assert!(text.contains(DEFAULT_MAP), "the choice's declaration");
    text.replace(DEFAULT_MAP, &format!("@uniform colour_map: u32 = {k} "))
}

/// Both poles, a site, and between sites on and off the equator: few, because each draw compiles its shader.
fn directions() -> Vec<[f64; 3]> {
    let at = |lat: f64, lon: f64| [lat.cos() * lon.cos(), lat.cos() * lon.sin(), lat.sin()];
    vec![
        [0.0, 0.0, 1.0],
        [0.0, 0.0, -1.0],
        at(0.0, 0.0),
        at(-0.8, 2.2),
        at(0.0, 6.0),
    ]
}

fn check_twin(twin: &dyn Fn(&str, [f64; 3]) -> Rgb) {
    let gpu = GpuHarness::new().expect("a GPU device");
    let mut most = 0.0_f64;
    for (k, map) in MAPS.into_iter().enumerate() {
        let text = node(k);
        for n in directions() {
            let got = draw(&gpu, &text, n.map(|x| x as f32)).map(f64::from);
            let want = twin(map, n);
            for c in 0..3 {
                most = most.max((got[c] - want[c]).abs());
                assert!(
                    (got[c] - want[c]).abs() <= 5e-4,
                    "the draw is not the twin's: {map} at {n:?}: {got:?} against {want:?}"
                );
            }
        }
    }
    println!("the drawn sphere is within {most:.2e} of its twin");
}

fn sphere(map: &str, n: [f64; 3]) -> Rgb {
    lut_sphere::named(map)
        .unwrap_or_else(|| panic!("{map} is not offered"))
        .colour(n)
}

#[test]
fn lut_sphere_draw_is_the_twin() {
    check_twin(&sphere);
}

negative_control!(
    lut_sphere_draw_is_the_twin,
    "a twin twice as sharp",
    expected = "the draw is not the twin's: viridis",
    check_twin(&|map, n| {
        let k = 2.0 * ledger::constants::LUT_SPHERE_KAPPA.number();
        lut_sphere::sphere(&|t| render::colour::lut::colour(map, t).expect("a map"), k).colour(n)
    })
);

fn check_invalid(expected: [f32; 3]) {
    let gpu = GpuHarness::new().expect("a GPU device");
    for n in [
        [f32::NAN, 0.0, 1.0],
        [0.0, f32::INFINITY, 0.0],
        [0.0, 0.0, f32::NEG_INFINITY],
    ] {
        let got = draw(&gpu, &node(0), n);
        assert!(
            (0..3).all(|c| (got[c] - expected[c]).abs() <= 1e-6),
            "no direction draws {got:?}, not the invalid colour {expected:?}"
        );
    }
}

#[test]
fn lut_sphere_invalid_direction_draws_the_invalid_colour() {
    check_invalid([0.00699541, 0.00699541, 0.009134059]);
}

negative_control!(
    lut_sphere_invalid_direction_draws_the_invalid_colour,
    "black for the invalid colour",
    expected = "not the invalid colour",
    check_invalid([0.0; 3])
);
