//! Measurement M-E: the fragment's table route against `place` over depth (`render::table_route`).
//!
//! **Fixtures, stated before the run.** Each chart of the first slice (the latent chart, the shape sphere's exponential
//! map, the `(L_z, E)` chart), a view of 8 × 8 adjacent depth-`d` cells about the square's centre `(0.5, 0.5)`
//! (`|x₀| = 0.5` per component; the spacing between samples is `2⁻ᵈ`), at `t = 0`, at depths 3 (the whole square is the
//! eight cells), 10, 16, 20, 21, 25 and 30. The slopes' size is the chart's `σ_min(J)`, printed per row's median. A
//! sample's state is the chart's f64 decode at its cell's f64 centre; the fragment's chart point is the cell centre
//! narrowed to f32 (`slice_uv`), so past the f32 spacing at 0.5 (2⁻²⁴) it cannot tell neighbours apart.
//!
//! **Routes:** the table with `k = 4` Newton steps on the generated forward code; the table alone. The generated encode
//! and a morph frame are not on this fragment route (`engine`'s `fragment_table_route_morph` holds the morph's
//! `s = 2⁻¹⁰` to `1 − 2⁻¹⁰`).
//!
//! **Reported:** per route and depth the distance `d` from the fragment's point to `place`'s, in sample spacings, median
//! and worst, and its ratio to `tol/σ_min(J)` (`tol = 128·ε₆₄`), and the first depth at which the worst exceeds one
//! spacing.
//!
//! **Prediction, written before the run and never asserted:** the table-with-Newton route's worst `d` first exceeds one
//! spacing at about depth 20 (the chart point's f32 spacing, 2⁻²⁴ at 0.5, passes the sample spacing 2⁻ᵈ at d = 24, and
//! the state's f32 rounding, 10⁻⁷, over `σ_min`, passes it earlier).
//!
//! **PASS** (asserted): the table-with-Newton route's worst `d` is at most one spacing at depths 3, 10 and 16.
//! **Positive controls, either failing voids the run:** a fragment answer offset by one and a half spacings shows
//! `d ≥ 1`; the fragment's algorithm in f64 on the CPU stays within one spacing at depth 25 where the GPU's f32 run does
//! not.

use render::presets::DecodeChart;
use validation::gpu::GpuHarness;
use validation::negative_control;
use validation::table_route::{measure, Fault, Offset, Row, Setup};

const DEPTHS: [u32; 7] = [3, 10, 16, 20, 21, 25, 30];
const PASS_DEPTHS: [u32; 3] = [3, 10, 16];
const CHARTS: [DecodeChart; 3] = [
    DecodeChart::Latent,
    DecodeChart::ShapeSphere,
    DecodeChart::InvariantLE,
];

fn rows(gpu: &GpuHarness, chart: DecodeChart, depth: u32, steps: u32) -> Vec<Row> {
    measure(
        &Setup {
            chart,
            side: 8,
            table: 64,
            keys: 64,
            scan: 16,
            steps,
            offset: Offset::On,
            fault: Fault::None,
            depth: Some(depth),
        },
        Some((gpu.device(), gpu.queue())),
    )
    .unwrap_or_else(|e| panic!("{e}"))
}

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

/// The median and worst of `d` in spacings, and the median ratio to `tol/σ_min`.
fn summary(
    rows: &[Row],
    depth: u32,
    shift: f64,
    point: impl Fn(&Row) -> [f64; 2],
) -> (f64, f64, f64) {
    let spacing = (-f64::from(depth)).exp2();
    let mut d: Vec<f64> = rows
        .iter()
        .map(|r| {
            let p = point(r);
            dist([p[0] + shift * spacing, p[1]], r.place_point) / spacing
        })
        .collect();
    d.sort_by(f64::total_cmp);
    let tol = 128.0 * f64::EPSILON;
    let mut ratio: Vec<f64> = rows
        .iter()
        .map(|r| dist(point(r), r.place_point) / (tol / r.sigma_min))
        .collect();
    ratio.sort_by(f64::total_cmp);
    (d[d.len() / 2], d[d.len() - 1], ratio[ratio.len() / 2])
}

fn check(shift: f64) {
    let gpu = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
    for chart in CHARTS {
        for (route, steps) in [("table + Newton", 4), ("table alone", 0)] {
            let mut first = None;
            for depth in DEPTHS {
                let r = rows(&gpu, chart, depth, steps);
                let (median, worst, ratio) = summary(&r, depth, shift, |r| r.point);
                if worst > 1.0 && first.is_none() {
                    first = Some(depth);
                }
                println!(
                    "fragment_place_depth {chart:?} {route} depth {depth}: median {median:.3e} worst {worst:.3e} spacings; median ratio to tol/σ_min {ratio:.3e}"
                );
                if steps > 0 && PASS_DEPTHS.contains(&depth) {
                    assert!(
                        worst <= 1.0,
                        "{chart:?} {route} depth {depth}: the worst distance from place is {worst:.3e} spacings, over one"
                    );
                }
                if depth == 25 && steps > 0 {
                    let cpu = summary(&r, depth, 0.0, |r| r.cpu_point).1;
                    println!(
                        "fragment_place_depth {chart:?}: the algorithm in f64 on the CPU at depth 25: worst {cpu:.3e} spacings (GPU f32: {worst:.3e})"
                    );
                    assert!(
                        cpu <= 1.0 && worst > 1.0,
                        "void: at depth 25 the f64 run is {cpu:.3e} and the f32 run {worst:.3e} spacings; the control needs the first within one and the second not"
                    );
                }
            }
            println!(
                "fragment_place_depth {chart:?} {route}: first depth with the worst over one spacing: {first:?}"
            );
        }
    }
}

#[test]
fn fragment_place_depth() {
    check(0.0);
}

negative_control!(
    fragment_place_depth,
    "a fragment answer offset by one and a half spacings must fail the pass",
    expected = "the worst distance from place",
    check(1.5)
);
