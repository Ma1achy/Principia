//! The legend of a stain coloured by Chart position (`engine::contract::legend::drawn`): its keys are read through the
//! colour node's CPU twin at the node's own params, never a copy of its colours.
//!
//! Pass criteria, fixed before the run:
//! - the State map on the latent view gives a key naming the base and a results key whose four swatches are the
//!   shader's: "left the chart, no value" and "past the edge, no value" the 8-bit codes the node's WGSL draws, code for
//!   code, "undetermined" the presentation's invalid colour, and "after its end" the node's `ended` param as edited;
//! - "Along x" gives a bar of `bar_samples` samples whose ends are the 1D ramp's first and last stops, each within one
//!   8-bit code; the Torus at 8 across names its period, 0.125 × 0.125 chart units; on the shape sphere the Palette's
//!   Fibonacci cells are named with their count.

use std::collections::BTreeMap;

use engine::contract::legend::drawn::{legend, Frame};
use engine::contract::legend::{Legend, LegendKey, SwatchStyle};
use engine::contract::stain::chart_position::{is_colour, is_source};
use engine::contract::stain::graph::{NodeId, Occupant, StainGraph};
use engine::field::{Field, Outcome};
use validation::negative_control;

const NODE: &str = include_str!("../../render/shaders/wgsl/frag/colour/chart_position_result.wgsl");
const BAR: usize = 16;

fn state_map() -> StainGraph {
    engine::contract::stain::preset::library()
        .unwrap_or_else(|e| panic!("{e}"))
        .into_iter()
        .find(|p| p.id == "state_map")
        .expect("the State map preset")
        .graph
}

/// The State map's Chart position source and colour node.
fn nodes(g: &StainGraph) -> (NodeId, NodeId) {
    let find = |f: fn(&str) -> bool| {
        g.nodes()
            .find(|n| matches!(&n.occupant, Occupant::Named(name) if f(name)))
            .map(|n| n.id)
            .expect("the node")
    };
    (find(is_source), find(is_colour))
}

fn legend_of(g: &StainGraph) -> Legend {
    let field = Field {
        size: [2, 1],
        outcomes: vec![
            Outcome {
                state: 1,
                detail: 0
            };
            2
        ],
    };
    legend(
        &Frame {
            graph: g,
            field: &field,
            records: None,
            ranges: &BTreeMap::new(),
            horizon_steps: 400,
            bar_samples: BAR,
        },
        &[1, 1],
    )
}

/// The 8-bit code the node's WGSL draws for a `dbg_srgb8(vec3<u32>(…))` after `status == {status}u`.
fn shader_code(status: u32) -> [u8; 3] {
    let line = NODE
        .lines()
        .find(|l| l.contains(&format!("if (status == {status}u)")) && l.contains("dbg_srgb8"))
        .unwrap_or_else(|| panic!("the node draws no 8-bit code for status {status}"));
    let inner = line
        .split("vec3<u32>(")
        .nth(1)
        .and_then(|r| r.split(')').next())
        .expect("a code");
    let v: Vec<u8> = inner
        .split(',')
        .map(|x| x.trim().trim_end_matches('u').parse().expect("a byte"))
        .collect();
    [v[0], v[1], v[2]]
}

fn swatches(key: &LegendKey) -> Vec<(String, [u8; 3])> {
    let LegendKey::Categorical { entries, .. } = key else {
        panic!("not a categorical key: {key:?}");
    };
    entries
        .iter()
        .map(|e| match e.swatch {
            SwatchStyle::Flat(c) => (e.label.clone(), c),
            other => panic!("`{}` drawn {other:?}", e.label),
        })
        .collect()
}

fn title(key: &LegendKey) -> &str {
    match key {
        LegendKey::Categorical { title, .. }
        | LegendKey::Number { title, .. }
        | LegendKey::Ramp { title, .. } => title,
    }
}

/// `edit` false leaves each setting on the node unmade while the expectations still hold it.
fn check(edit: bool) {
    let mut g = state_map();
    let (source, colour) = nodes(&g);
    g.set_param(source, "view", vec![1.0])
        .expect("the latent view");
    let set = |g: &mut StainGraph, name: &str, v: Vec<f64>| {
        if edit {
            g.set_param(colour, name, v)
                .unwrap_or_else(|e| panic!("{name}: {e:?}"));
        }
    };
    set(&mut g, "ended", vec![1.0, 0.0, 0.0]);
    let l = legend_of(&g);
    println!("{:#?}", l.keys.iter().map(title).collect::<Vec<_>>());
    assert_eq!(l.keys.len(), 2, "the keys: {l:?}");
    assert!(
        title(&l.keys[0]).ends_with("one-to-one"),
        "the base is not named: {}",
        title(&l.keys[0])
    );
    let invalid = render::present::PRESENT_INVALID_SRGB8;
    assert_eq!(
        swatches(&l.keys[1]),
        vec![
            ("left the chart, no value".to_owned(), shader_code(6)),
            ("past the edge, no value".to_owned(), shader_code(7)),
            ("undetermined".to_owned(), invalid),
            ("after its end".to_owned(), [255, 0, 0]),
        ],
        "a result's swatch is not the shader's"
    );

    set(&mut g, "gradient", vec![2.0]);
    let l = legend_of(&g);
    let LegendKey::Ramp {
        samples,
        title: bar,
        ..
    } = &l.keys[0]
    else {
        panic!("along x is not a bar: {:?}", l.keys[0]);
    };
    assert!(bar.ends_with("along x"), "the bar's title: {bar}");
    assert_eq!(samples.len(), BAR, "the bar's samples");
    let stops = render::chart_position::slot::RAMP_SRGB8;
    for (got, want) in [(samples[0], stops[0]), (samples[BAR - 1], stops[2])] {
        assert!(
            (0..3).all(|k| got[k].abs_diff(want[k]) <= 1),
            "the bar's end {got:?} is not the ramp's stop {want:?}"
        );
    }

    set(&mut g, "gradient", vec![1.0]);
    set(&mut g, "repeats", vec![5.0]);
    let l = legend_of(&g);
    let LegendKey::Number { range, .. } = &l.keys[0] else {
        panic!("the Torus is not named: {:?}", l.keys[0]);
    };
    assert_eq!(
        range, "period 0.125 × 0.125 chart units",
        "the Torus's period"
    );

    g.set_param(source, "target", vec![1.0])
        .expect("the sphere");
    set(&mut g, "base", vec![2.0]);
    set(&mut g, "tiling", vec![7.0]);
    let l = legend_of(&g);
    assert!(
        title(&l.keys[0]).ends_with("Palette, Fibonacci cells, 6 across"),
        "the sphere's Palette is not named: {}",
        title(&l.keys[0])
    );
}

#[test]
fn drawn_chart_position_keys_are_the_twins() {
    check(true);
}

negative_control!(
    drawn_chart_position_keys_are_the_twins,
    "the node's settings left unmade while the legend is held to them fails",
    expected = "a result's swatch is not the shader's",
    check(false)
);
