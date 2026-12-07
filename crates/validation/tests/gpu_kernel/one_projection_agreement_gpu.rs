//! The one projection's generated half: `crates/render/wgsl/project.wgsl`, the translation of
//! `kernel::stage::fragment`'s `project_*` entries, run on the GPU against `place`'s f64 encode route over the states
//! of `one_projection_agreement`, under the same criteria (that file's header): the point as the state it shows within
//! `F` f32 eps outside the near-clamp states, `leaves` equal outside the margin band, the same coverage.
//!
//! The snippet is the translation's and is emitted by `cargo xtask build-kernel --bless`; this test fails, never skips,
//! where it is missing. Control: the latent chart's answer taken from the shape sphere's section fails.

#[path = "../projection/mod.rs"]
mod projection;

use std::path::Path;

use projection::*;
use render::bind::ViewOutput;
use render::presets::DecodeChart;
use validation::decode_preset::Scene;
use validation::gpu::GpuHarness;
use validation::negative_control;

fn snippet() -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/render/wgsl/project.wgsl");
    std::fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "{}: {e}; `cargo xtask build-kernel --bless` emits it",
            path.display()
        )
    })
}

/// The text of section `name` of the snippet file.
fn section(text: &str, name: &str) -> String {
    let open = format!("// ── section {name} ──");
    let close = format!("// ── end {name} ──");
    let a = text
        .find(&open)
        .unwrap_or_else(|| panic!("project.wgsl has no section {name}"));
    let b = text
        .find(&close)
        .unwrap_or_else(|| panic!("project.wgsl has no end of section {name}"));
    text[a..b].to_owned()
}

fn lit(x: f32) -> String {
    format!("bitcast<f32>({:#010x}u)", x.to_bits())
}

fn section_name(chart: DecodeChart) -> &'static str {
    match chart {
        DecodeChart::Latent => "latent",
        DecodeChart::ShapeSphere => "shape_sphere",
        DecodeChart::InvariantLE => "invariant_le",
        DecodeChart::InvariantLK => "invariant_lk",
        DecodeChart::MassSimplex => "mass_simplex",
        other => panic!("{other:?} has no projection"),
    }
}

/// The GPU's answers on `chart` for each of `states`, the chart's own section unless `section_of` says another.
fn gpu_answers(
    gpu: &GpuHarness,
    text: &str,
    chart: DecodeChart,
    section_of: DecodeChart,
    states: &[kernel::decode::Ic<f32>],
) -> Vec<Answer> {
    let n = states.len() as u32;
    let scene = Scene::lattice(chart, [n, 1], 10).expect("a scene");
    let mut arms = String::new();
    for (i, s) in states.iter().enumerate() {
        let v2 = |v: [f32; 2]| format!("vec2<f32>({}, {})", lit(v[0]), lit(v[1]));
        arms.push_str(&format!(
            "        case {i}u: {{ m = vec3<f32>({}, {}, {}); r = array<vec2<f32>, 3>({}, {}, {}); \
             p = array<vec2<f32>, 3>({}, {}, {}); }}\n",
            lit(s.m[0]),
            lit(s.m[1]),
            lit(s.m[2]),
            v2(s.r[0]),
            v2(s.r[1]),
            v2(s.r[2]),
            v2(s.p[0]),
            v2(s.p[1]),
            v2(s.p[2]),
        ));
    }
    let view = format!(
        "{}\n{}\nfn view(rc: RenderContext, l: Lanes) -> vec4<u32> {{
    var m: vec3<f32>;
    var r: array<vec2<f32>, 3>;
    var p: array<vec2<f32>, 3>;
    switch (u32(l.screen.pixel.x)) {{
{arms}        default: {{}}
    }}
    let o = frag_project(m, r, p);
    return vec4<u32>(bitcast<u32>(o.point.x), bitcast<u32>(o.point.y), select(0u, 1u, o.leaves), 0u);
}}
",
        section(text, "types"),
        section(text, section_name(section_of)),
    );
    let image = scene
        .draw_view(gpu.device(), gpu.queue(), &view, ViewOutput::Words)
        .expect("the projection's view draws");
    (0..n)
        .map(|x| {
            let w = image.words(x, 0);
            Answer {
                point: [
                    f64::from(f32::from_bits(w[0])),
                    f64::from(f32::from_bits(w[1])),
                ],
                leaves: w[2] != 0,
            }
        })
        .collect()
}

fn run(fault: &str) {
    let wrong_section = fault == "wrong_section";
    let text = snippet();
    let gpu = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
    let states = seeded();
    let f = factor();
    let mut by_chart = std::collections::HashMap::new();
    for chart in CHARTS {
        let section_of = if wrong_section && chart == DecodeChart::Latent {
            DecodeChart::ShapeSphere
        } else {
            chart
        };
        by_chart.insert(
            section_name(chart),
            gpu_answers(&gpu, &text, chart, section_of, &states),
        );
    }
    let rep = compare(
        &states,
        &|chart, _u, i, _ic| {
            let mut a = by_chart[section_name(chart)][i];
            if fault == "leaves_inverted" {
                a.leaves = !a.leaves;
            }
            a
        },
        f,
    );
    eprintln!(
        "one_projection_agreement_gpu: {} states, band {}, left outside band {}, placed outside band {}, worst {:.3} \
         eps at {} (criterion {f}); {} states near a clamp, worst {:.3} eps there (reported)",
        rep.states,
        rep.band,
        rep.left_outside_band,
        rep.placed_outside_band,
        rep.worst,
        rep.worst_at,
        rep.near_clamp,
        rep.near_clamp_worst
    );
    assert!(
        rep.failures.is_empty(),
        "the generated WGSL disagrees with the f64 reference: {:?}",
        &rep.failures[..rep.failures.len().min(5)]
    );
    assert!(
        rep.band > 0,
        "the seeded states put none in the margin band"
    );
    assert!(
        rep.left_outside_band > 0 && rep.placed_outside_band > 0,
        "the seeded states leave no state of one status outside the band"
    );
}

#[test]
fn one_projection_agreement_gpu() {
    run("");
}

negative_control!(
    one_projection_agreement_gpu,
    "the latent chart's answer taken from the shape sphere's section must fail",
    expected = "the generated WGSL disagrees with the f64 reference",
    run("wrong_section")
);

#[test]
fn one_projection_agreement_gpu_status() {
    run("");
}

negative_control!(
    one_projection_agreement_gpu_status,
    "an answer with its status inverted must fail the status check outside the band",
    expected = "the generated WGSL disagrees with the f64 reference",
    run("leaves_inverted")
);
