//! The fragment's table route on a morph frame (arm 3 of `fragment_table_route`; the table alone, since a blend has no
//! generated forward code in the fragment): the latent chart to the exponential-map sphere at `s = 0.25`, `0.5` and
//! `0.75`, 16 × 16 pixel centres, a 64-node table baked from the blend's f64 forward map and searched in the fragment.
//!
//! **Criteria, written before the first run.** Asserted: the fragment's node is as near the state, on the CPU table's own
//! node values, as the CPU `Scan(16)` answer, within `AGREE = 3·10⁻⁵` (as `render`'s `fragment_table_route_search`).
//! Reported and labelled, none asserted (approximate is acceptable during a morph): the distance of the
//! fragment's node point from `place_blend`'s, in nodes, median and worst. Control: a table off by one node in the pack
//! fails the asserted agreement.

use engine::backwards_table::{state_blocks, Route, Table};
use engine::blend_place::place_blend;
use engine::contract::sim_config::Plane;
use engine::path::blend::{Blend, Blocks, ChartLeaves, Forward, LatentLeaves, Leaves, Pixel};
use engine::path::{BlendPath, View};
use kernel::chart::lock_solve::{Damping, Spec};
use kernel::chart::{Latent, ShapeSphere};
use kernel::decode::Ic;
use kernel::encode::place::{blocks, Reading, Settings};
use kernel::generated::links::{Defaults, LinkParams};
use render::presets::DecodeChart;
use validation::decode_preset::Scene;
use validation::first_slice::{Preset, GRIDS};
use validation::gpu::GpuHarness;
use validation::negative_control;

use crate::path_shim;
use path_shim::sim_of;

const SIDE: usize = 16;
const TABLE: usize = 64;
const AGREE: f64 = 3e-5;
const STEP: f64 = 1e-6;
const TOLERANCE: f64 = 128.0 * f64::EPSILON;

fn settings(max_iterations: u32) -> Settings {
    Settings {
        solve: Spec::new(
            max_iterations,
            32.0 * f64::EPSILON,
            1e-10,
            1e-12,
            Damping {
                initial: 1e-3,
                increase: 10.0,
                decrease: 0.1,
                ceiling: 1e12,
            },
        ),
        tolerance: TOLERANCE,
        distinct: 1e-6,
        reading: Reading::Signed,
        params: LinkParams::DEFAULT,
        curve_tolerance: 0.0,
    }
}

fn plane_of(chart: &Latent<f32>) -> Plane {
    Plane {
        z0: chart.z0.map(f64::from),
        q1: chart.q1.map(f64::from),
        q2: chart.q2.map(f64::from),
    }
}

/// One blend pair at `s`: its frame, and the state a pixel shows.
fn pixel_state<L: Leaves>(blend: &Blend, leaves: &L, at: [f64; 2]) -> Option<Ic<f64>> {
    match blend.decode(leaves, at) {
        Ok(Pixel::State { decoded, .. }) if blocks(&decoded.ic).iter().all(|c| c.is_finite()) => {
            Some(decoded.ic)
        }
        _ => None,
    }
}

fn forward<L: Leaves>(blend: &Blend, leaves: &L, p: [f64; 2]) -> Option<[f64; 9]> {
    match blend.forward(leaves, p) {
        Ok(Forward::Point { blocks, .. }) => Some(Blocks::vector(&blocks)),
        _ => None,
    }
}

type Pair1 = (
    LatentLeaves<Defaults>,
    ChartLeaves<ShapeSphere<f32>, Defaults>,
);
/// The latent chart to the exponential-map sphere at `s`.
fn pair1(s: f64) -> (Blend, Pair1, Latent<f64>, ShapeSphere<f32>) {
    let latent = <Latent<f32> as Preset>::quad(GRIDS[0], [SIDE, SIDE]);
    let sphere = <ShapeSphere<f32> as Preset>::quad(GRIDS[0], [SIDE, SIDE]);
    let plane = plane_of(&latent.chart);
    let mut sim = sim_of(&plane);
    sim.chart.window = sphere.window;
    let to = View::kernel(&sphere.chart, sim).expect("the shape sphere is a registry chart");
    let blend =
        Blend::new(View::latent(sim_of(&plane)), to, BlendPath::BlockLine, s).expect("a blend");
    let leaves = (
        LatentLeaves::new(),
        ChartLeaves::new(sphere.chart).expect("a registry chart"),
    );
    let end = Latent {
        z0: plane.z0,
        q1: plane.q1,
        q2: plane.q2,
    };
    (blend, leaves, end, sphere.chart)
}

#[derive(Clone, Copy, PartialEq)]
enum Fault {
    None,
    OffByOneNode,
}

fn check(fault: Fault) {
    let gpu = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
    for s in [0.25, 0.5, 0.75] {
        let (blend, leaves, a, b) = pair1(s);
        let ends = (&a, &b);
        let mut nodes: Vec<Option<[f64; 9]>> = (0..TABLE * TABLE)
            .map(|k| {
                let c = |i: usize| (i as f64 + 0.5) / TABLE as f64;
                forward(&blend, &leaves, [c(k % TABLE), c(k / TABLE)])
            })
            .collect();
        let judge = Table::from_nodes(TABLE, TABLE, nodes.clone());
        if fault == Fault::OffByOneNode {
            nodes.rotate_left(1);
        }
        let table = Table::from_nodes(TABLE, TABLE, nodes);
        let mut states = Vec::new();
        for j in 0..SIDE {
            for i in 0..SIDE {
                let at = [
                    (i as f64 + 0.5) / SIDE as f64,
                    (j as f64 + 0.5) / SIDE as f64,
                ];
                if let Some(ic) = pixel_state(&blend, &leaves, at) {
                    states.push(ic);
                }
            }
        }
        assert!(
            states.len() * 10 >= SIDE * SIDE * 9,
            "s = {s}: too few pixels carry a state"
        );
        let queries: Vec<[f32; 15]> = states
            .iter()
            .map(|st| {
                let mut w = [0f32; 15];
                for b in 0..3 {
                    w[b] = st.m[b] as f32;
                    w[3 + 2 * b] = st.r[b][0] as f32;
                    w[4 + 2 * b] = st.r[b][1] as f32;
                    w[9 + 2 * b] = st.p[b][0] as f32;
                    w[10 + 2 * b] = st.p[b][1] as f32;
                }
                w
            })
            .collect();
        // One one-pixel sample a state: the scene is a square of the next side up, the surplus samples ignored.
        let side = (states.len() as f64).sqrt().ceil() as u32;
        let mut scene = Scene::lattice(DecodeChart::Latent, [side, side], 10).expect("a scene");
        let mut padded = queries.clone();
        padded.resize((side * side) as usize, [1.0; 15]);
        scene.table = table.packed().with_queries(&padded).words;
        let words = scene
            .table_route(gpu.device(), gpu.queue(), 16, 0)
            .expect("the table route draws");
        let spec = settings(200);
        let mut far = Vec::new();
        for (q, st) in states.iter().enumerate() {
            let target = state_blocks(st);
            let node = words[q][2] as usize;
            let v = judge.node(node).expect("a node with a value");
            let d = (0..9)
                .map(|k| (v[k] - target[k]).powi(2))
                .sum::<f64>()
                .sqrt();
            let cpu = judge
                .find_either(&target, Route::Scan(16))
                .expect("a node")
                .distance;
            assert!(
                d <= cpu + AGREE,
                "s = {s} sample {q}: the fragment's node is {d:e} from the state, the CPU table's {cpu:e}: over {AGREE:e}"
            );
            let seed = judge.point(
                judge
                    .find_either(&target, Route::Exhaustive)
                    .expect("a node")
                    .node,
            );
            let placed = place_blend::<Defaults, _, _, _, 1>(
                &blend,
                &leaves,
                ends,
                STEP,
                st,
                &[seed],
                &spec,
            );
            let p = judge.point(node);
            far.push(
                ((p[0] - placed.point[0]).powi(2) + (p[1] - placed.point[1]).powi(2)).sqrt()
                    * TABLE as f64,
            );
        }
        far.sort_by(f64::total_cmp);
        println!(
            "fragment_table_route_morph latent to sphere s = {s}: {} samples; distance of the fragment's point from place_blend's (reported, labelled approximate, none asserted): median {:.2} worst {:.2} nodes",
            far.len(),
            far[far.len() / 2],
            far[far.len() - 1]
        );
    }
}

#[test]
fn fragment_table_route_morph() {
    check(Fault::None);
}

negative_control!(
    fragment_table_route_morph,
    "a table off by one node in the pack must fail the agreement with the CPU table",
    expected = "the fragment's node is",
    check(Fault::OffByOneNode)
);
