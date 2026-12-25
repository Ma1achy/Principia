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
//! - The state map's block (SM9): on the latent view the first key is the slot drawn over the target chart, 96 texels
//!   across in the chart's own aspect ratio (96 × 96 on the latent plane, 96 × 48 on the sphere, 96 × 83 on the
//!   simplex), and under a Replace-L brightness it stays first, before the brightness key, and is bitwise the block of
//!   the same colour node with no brightness. The control sets the colour node's base under the brightness to "Along x":
//!   the comparison must then see the block change.
//! - The Torus's stated period: at every Repeats, the "period P × P_y" the legend states is the colour's period: the
//!   slot's colour at `u` and `u + P`, and at `v` and `v + P_y`, agree to 1e-12 over a sweep from −2 to 3 in chart units.
//!   The control takes the period of one Repeats more (an off-by-one in the count): the colours must then differ.

use std::collections::BTreeMap;

use engine::contract::legend::drawn::{legend, Frame};
use engine::contract::legend::{Legend, LegendKey, SwatchStyle};
use engine::contract::stain::chart_position::{is_colour, is_source};
use engine::contract::stain::graph::{NodeId, Occupant, StainGraph};
use engine::field::{Field, Outcome};
use validation::negative_control;

const NODE: &str = include_str!("../../render/shaders/wgsl/frag/map/chart_position_result.wgsl");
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
        | LegendKey::Ramp { title, .. }
        | LegendKey::Values { title, .. }
        | LegendKey::Chart { title, .. } => title,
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
    assert_eq!(l.keys.len(), 3, "the keys: {l:?}");
    assert!(
        matches!(&l.keys[0], LegendKey::Chart { .. }),
        "the block is not first: {}",
        title(&l.keys[0])
    );
    assert!(
        title(&l.keys[1]).ends_with("one-to-one"),
        "the base is not named: {}",
        title(&l.keys[1])
    );
    let invalid = render::present::PRESENT_INVALID_SRGB8;
    assert_eq!(
        swatches(&l.keys[2]),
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
    } = &l.keys[1]
    else {
        panic!("along x is not a bar: {:?}", l.keys[1]);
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
    let LegendKey::Number { range, .. } = &l.keys[1] else {
        panic!("the Torus is not named: {:?}", l.keys[1]);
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
        title(&l.keys[1]).ends_with("Palette, Fibonacci cells, 6 across"),
        "the sphere's Palette is not named: {}",
        title(&l.keys[1])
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

/// The State map's colour fed through a Replace-L brightness: the outcome × t_end preset with its colour node and
/// source swapped for Chart position's, so the lightness, its bar and its styles stay.
fn under_brightness() -> StainGraph {
    let mut g = engine::contract::stain::preset::library()
        .unwrap_or_else(|e| panic!("{e}"))
        .into_iter()
        .find(|p| p.id == "outcome_t_end")
        .expect("the outcome × t_end preset")
        .graph;
    let (source, colour) = {
        let named = |name: &str| {
            g.nodes()
                .find(
                    |n| matches!(&n.occupant, Occupant::Named(o) | Occupant::Field(o) if o == name),
                )
                .map(|n| n.id)
                .unwrap_or_else(|| panic!("no `{name}` node"))
        };
        (named("state"), named("outcome_state"))
    };
    let (want_source, want_colour) = nodes(&state_map());
    let state_map = state_map();
    let occupant = |id: NodeId| state_map.node(id).expect("the node").occupant.clone();
    g.set_occupant(source, occupant(want_source))
        .expect("Chart position's source");
    g.set_occupant(colour, occupant(want_colour))
        .expect("Chart position's colour");
    g.set_param(source, "view", vec![1.0])
        .expect("the latent view");
    g
}

fn chart_key(l: &Legend) -> &engine::contract::legend::ChartPicture {
    match &l.keys[0] {
        LegendKey::Chart { picture, .. } => picture,
        other => panic!("the first key is not the block: {other:?}"),
    }
}

/// `along_x` sets the colour node under the brightness to "Along x" while the plain one keeps the one-to-one map.
fn check_block(along_x: bool) {
    let mut plain = state_map();
    let (source, _) = nodes(&plain);
    plain
        .set_param(source, "view", vec![1.0])
        .expect("the latent view");
    let lit = {
        let mut g = under_brightness();
        if along_x {
            let (_, colour) = nodes(&g);
            g.set_param(colour, "gradient", vec![2.0]).expect("Along x");
        }
        g
    };
    let (a, b) = (legend_of(&plain), legend_of(&lit));
    let titles: Vec<&str> = b.keys.iter().map(title).collect();
    println!("{titles:#?}");
    let bright = b
        .keys
        .iter()
        .position(|k| matches!(k, LegendKey::Ramp { title, .. } if title.starts_with("lightness")))
        .unwrap_or_else(|| panic!("no brightness key: {titles:?}"));
    assert!(bright > 0, "the brightness key comes before the block");
    let (pa, pb) = (chart_key(&a), chart_key(&b));
    assert_eq!(pa.size, [96, 96], "the latent block's size");
    let differing = pa
        .texels
        .iter()
        .zip(&pb.texels)
        .filter(|(x, y)| x != y)
        .count();
    println!(
        "block texels differing with and without the brightness: {differing} of {}",
        pa.texels.len()
    );
    assert_eq!(differing, 0, "the block depends on the brightness");

    let mut sphere = plain.clone();
    sphere
        .set_param(source, "target", vec![1.0])
        .expect("the sphere");
    assert_eq!(
        chart_key(&legend_of(&sphere)).size,
        [96, 48],
        "the sphere's block"
    );
}

#[test]
fn state_map_block_comes_first_with_no_brightness() {
    check_block(false);
}

negative_control!(
    state_map_block_comes_first_with_no_brightness,
    "a different base under the brightness must change the block the comparison reads",
    expected = "the block depends on the brightness",
    check_block(true)
);

/// The Torus's stated period read back from the legend at each Repeats, checked against the colour; `extra` adds one to
/// the count the checked period is taken at.
fn check_period(extra: u32) {
    use render::chart_position::slot::{NodeParams, Point, Quotient, REPEATS};
    let mut g = state_map();
    let (source, colour) = nodes(&g);
    g.set_param(source, "view", vec![1.0])
        .expect("the latent view");
    g.set_param(colour, "gradient", vec![1.0])
        .expect("the Torus");
    let mut worst = 0.0f64;
    for (at, &n) in REPEATS.iter().enumerate() {
        g.set_param(colour, "repeats", vec![at as f64])
            .expect("Repeats");
        let l = legend_of(&g);
        let LegendKey::Number { range, .. } = &l.keys[1] else {
            panic!("the Torus is not named: {:?}", l.keys[1]);
        };
        let p: Vec<f64> = range
            .trim_start_matches("period ")
            .trim_end_matches(" chart units")
            .split(" × ")
            .map(|x| x.parse().unwrap_or_else(|_| panic!("a period: {range}")))
            .collect();
        let scale = f64::from(n) / f64::from(n + extra);
        let (px, py) = (p[0] * scale, p[1] * scale);
        let slot = NodeParams {
            gradient: 1,
            repeats: at as u32,
            ..NodeParams::default()
        }
        .slot(Quotient::Plane);
        let lab = |u: f64, v: f64| {
            slot.colour(&Point::chart([u, v]))
                .expect("the Torus on the plane")
                .lab()
        };
        for i in 0..=50 {
            for j in 0..=50 {
                let (u, v) = (
                    -2.0 + 5.0 * f64::from(i) / 50.0,
                    -2.0 + 5.0 * f64::from(j) / 50.0,
                );
                let c = lab(u, v);
                for d in [lab(u + px, v), lab(u, v + py)] {
                    worst = worst.max((0..3).map(|k| (c[k] - d[k]).abs()).fold(0.0, f64::max));
                }
            }
        }
    }
    println!("the Torus's colour one stated period on: worst OKLab difference {worst:e}");
    assert!(
        worst <= 1e-12,
        "the stated period is not the colour's: {worst:e}"
    );
}

#[test]
fn torus_period_is_the_colours() {
    check_period(0);
}

negative_control!(
    torus_period_is_the_colours,
    "a period counted one Repeats too many is not the colour's",
    expected = "the stated period is not the colour's",
    check_period(1)
);
