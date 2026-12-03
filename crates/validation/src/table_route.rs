//! The fragment's table route against the CPU's (`render::table_route`; the tests `fragment_table_route` and
//! `fragment_place_depth`): a first-slice chart's backwards table baked on the CPU in f64, packed, bound to the
//! fragment, and the fragment's answer for states read back beside `place`'s, the f64 reference.
//!
//! **The fixtures.** A scene of `side × side` one-pixel samples on the chart's square (`Scene::lattice`), the table's
//! nodes the chart's f64 forward map ([`ChartMap`]) at the pixel centres of a `table × table` grid, so no sample sits on
//! a node. A sample's state is the chart's own f64 decode at its point (on the image) or that decode with the third
//! body moved and the inner pair's momentum scaled ([`Offset::Off`]: a state no point of the chart shows).

use engine::backwards_table::{Route, Table};
use kernel::chart::lock_solve::{Damping, Map, Spec};
use kernel::chart::{InvariantLE, Latent, ShapeSphere};
use kernel::decode::Ic;
use kernel::encode::place::{ChartMap, Nearest, Place, Reading, Settings, Status};
use kernel::generated::links::{Defaults, LinkParams};
use kernel::stage::fragment::FragmentChart;
use render::presets::DecodeChart;

use crate::decode_f32_eps::physics_key;
use crate::decode_preset::{uniforms, Scene};

/// Whether the states are the chart's own decodes or off its image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Offset {
    On,
    Off,
    /// The chart's own decodes with every momentum negated: the time reverse of a state on the image.
    Reversed,
}

/// A fault a control puts in the table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    None,
    /// Every node holds its neighbour's value: the table off by one node.
    OffByOneNode,
}

/// What a measurement is run at.
#[derive(Clone, Copy, Debug)]
pub struct Setup {
    pub chart: DecodeChart,
    /// The samples a side.
    pub side: u32,
    /// The table's nodes a side, and its key cells a side.
    pub table: usize,
    pub keys: usize,
    /// The key cells a side the fragment's search reads: 0 the baked bucket.
    pub scan: u32,
    /// The Newton steps on the generated forward code: 0 the table alone.
    pub steps: u32,
    pub offset: Offset,
    pub fault: Fault,
    /// The view's depth: the samples are adjacent cells of depth `d` about the square's centre, `2⁻ᵈ` apart, their
    /// truth the quad frames' f64 centres. `None`: the samples spread across the square.
    pub depth: Option<u32>,
}

/// One sample's answer, the fragment's and `place`'s.
#[derive(Clone, Debug)]
pub struct Row {
    /// The chart point the state was decoded at (on the image) or perturbed from.
    pub truth: [f64; 2],
    /// The fragment's chart point.
    pub point: [f64; 2],
    pub node: u32,
    pub reversed: bool,
    /// The fragment's squared residual, in f32, as the fragment sees it.
    pub residual2: f32,
    /// The distance from the state's blocks to the fragment's node, in f64.
    pub node_distance: f64,
    /// The CPU table's `Scan(w)` answer's distance, `find_either`, in f64.
    pub cpu_distance: f64,
    /// The exhaustive reference's distance.
    pub best_distance: f64,
    /// The distance from the state's blocks to the chart's forward value at the fragment's point, in f64: the state
    /// residual of the fragment's answer.
    pub residual: f64,
    /// `place`'s point, residual and whether it converged.
    pub place_point: [f64; 2],
    pub place_residual: f64,
    pub placed: bool,
    /// `σ_min(J)` at the truth (on the image) or at `place`'s point, `J` the chart's slopes into the blocks.
    pub sigma_min: f64,
    /// The fragment's algorithm run in f64 on the CPU: the exhaustive node, then four Gauss–Newton steps on the chart's
    /// exact slopes.
    pub cpu_point: [f64; 2],
    /// The first-order optimality of the fragment's point: `‖P r‖/‖r‖`, `P` the projection onto `J`'s tangent plane.
    pub optimality: f64,
}

fn settings() -> Settings {
    Settings {
        solve: Spec::new(
            200,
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
        tolerance: 128.0 * f64::EPSILON,
        distinct: 1e-6,
        reading: Reading::Signed,
        params: LinkParams::DEFAULT,
        curve_tolerance: 0.0,
    }
}

/// The smallest singular value of the two columns `j`.
fn sigma_min(j: &[[f64; 9]; 2]) -> f64 {
    let dot = |a: &[f64; 9], b: &[f64; 9]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
    let (a, b, c) = (dot(&j[0], &j[0]), dot(&j[0], &j[1]), dot(&j[1], &j[1]));
    let mean = 0.5 * (a + c);
    let radius = (0.25 * (a - c) * (a - c) + b * b).sqrt();
    (mean - radius).max(0.0).sqrt()
}

/// `‖P r‖/‖r‖`: the share of the residual `r` outside the span of the two columns `j`, the first-order optimality of a
/// nearest point (zero where `r` is orthogonal to the tangent plane).
fn optimality(j: &[[f64; 9]; 2], r: &[f64; 9]) -> f64 {
    let dot = |a: &[f64; 9], b: &[f64; 9]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
    let norm = dot(r, r).sqrt();
    if norm == 0.0 {
        return 0.0;
    }
    let (a, b, c) = (dot(&j[0], &j[0]), dot(&j[0], &j[1]), dot(&j[1], &j[1]));
    let (g1, g2) = (dot(&j[0], r), dot(&j[1], r));
    let det = a * c - b * b;
    if det.is_nan() || det <= 0.0 {
        return f64::NAN;
    }
    let (s1, s2) = ((c * g1 - b * g2) / det, (a * g2 - b * g1) / det);
    let inside: [f64; 9] = std::array::from_fn(|k| s1 * j[0][k] + s2 * j[1][k]);
    dot(&inside, &inside).sqrt() / norm
}

/// The perturbation of a state off the chart's image: the third body moved, the inner pair's momentum scaled.
fn off_image(ic: &Ic<f64>) -> Ic<f64> {
    let mut o = *ic;
    o.r[2][0] += 0.02;
    o.r[2][1] -= 0.015;
    o.p[1] = o.p[1].map(|c| c * 1.03);
    o
}

fn measure_of<C>(
    setup: &Setup,
    scene: &mut Scene,
    gpu: Option<(&wgpu::Device, &wgpu::Queue)>,
) -> Vec<Row>
where
    C: FragmentChart + kernel::chart::Chart<Param = f32>,
{
    use engine::backwards_table::state_blocks;
    let chart = C::from_uniform(&scene.uniforms.chart);
    let map = ChartMap::<Defaults, C>::new(&chart);
    let count = setup.side * setup.side;
    // The scene's frames are f32, so a deep cell's centre is formed here, in f64, from its index.
    let truth: Vec<[f64; 2]> = (0..count)
        .map(|q| match setup.depth {
            None => scene.point(q).map(f64::from),
            Some(d) => {
                let (i, j) = (u64::from(q % setup.side), u64::from(q / setup.side));
                let c0 = (1u64 << (d - 1)) - u64::from(setup.side / 2);
                [i, j].map(|k| ((c0 + k) as f64 * 2.0 + 1.0) * (-f64::from(d) - 1.0).exp2())
            }
        })
        .collect();
    let states: Vec<Ic<f64>> = truth
        .iter()
        .map(|&p| {
            let ic = engine::decode_dispatch::decode_only::<C, Defaults>(&chart, p, &physics_key())
                .expect("a first-slice chart decodes its own lattice")
                .ic;
            match setup.offset {
                Offset::On => ic,
                Offset::Off => off_image(&ic),
                Offset::Reversed => {
                    let mut r = ic;
                    r.p = r.p.map(|p| p.map(|c| -c));
                    r
                }
            }
        })
        .collect();
    let mut nodes: Vec<Option<[f64; 9]>> = (0..setup.table * setup.table)
        .map(|k| {
            let c = |i: usize| (i as f64 + 0.5) / setup.table as f64;
            map.value([c(k % setup.table), c(k / setup.table)])
        })
        .collect();
    if setup.fault == Fault::OffByOneNode {
        nodes.rotate_left(1);
    }
    let reference = match setup.fault {
        Fault::None => None,
        Fault::OffByOneNode => {
            let mut right = nodes.clone();
            right.rotate_right(1);
            Some(Table::from_nodes(setup.table, setup.keys, right))
        }
    };
    let table = Table::from_nodes(setup.table, setup.keys, nodes);
    // The CPU table the fragment's is judged against is the unfaulted one.
    let judge = reference.as_ref().unwrap_or(&table);
    let queries: Vec<[f32; 15]> = states
        .iter()
        .map(|s| {
            let mut w = [0f32; 15];
            for b in 0..3 {
                w[b] = s.m[b] as f32;
                w[3 + 2 * b] = s.r[b][0] as f32;
                w[4 + 2 * b] = s.r[b][1] as f32;
                w[9 + 2 * b] = s.p[b][0] as f32;
                w[10 + 2 * b] = s.p[b][1] as f32;
            }
            w
        })
        .collect();
    scene.table = table.packed().with_queries(&queries).words;
    let words = gpu.map(|(d, q)| {
        scene
            .table_route(d, q, setup.scan, setup.steps)
            .expect("the table route draws")
    });
    let spec = settings();
    states
        .iter()
        .enumerate()
        .map(|(q, state)| {
            let target = state_blocks(state);
            // Where the fragment answered by the time reverse, its goal is the reversed block vector.
            let answered_reversed = words.as_ref().is_some_and(|w| w[q][3] & 2 != 0);
            let goal: [f64; 9] = std::array::from_fn(|k| {
                if answered_reversed && k >= 5 {
                    -target[k]
                } else {
                    target[k]
                }
            });
            let dist = |v: &[f64; 9]| (0..9).map(|k| (v[k] - goal[k]).powi(2)).sum::<f64>().sqrt();
            let exhaustive = judge.find_either(&target, Route::Exhaustive);
            let seed = exhaustive.map_or([0.5, 0.5], |f| judge.point(f.node));
            let cpu = judge.find_either(&target, Route::Scan(setup.scan.max(1) as usize));
            let placed = Nearest(ChartMap::<Defaults, C>::new(&chart)).place::<Defaults, 1>(
                state,
                &[seed],
                &spec,
            );
            let w = words.as_ref().map(|w| w[q]);
            let (point, node, reversed, residual2) = match w {
                Some(w) => (
                    [
                        f64::from(f32::from_bits(w[0])),
                        f64::from(f32::from_bits(w[1])),
                    ],
                    w[2],
                    w[3] & 2 != 0,
                    f32::from_bits(w[4]),
                ),
                None => ([f64::NAN; 2], 0, false, f32::NAN),
            };
            let node_distance = judge.node(node as usize).map_or(f64::NAN, dist);
            let value = map.value(point);
            let residual = value.as_ref().map_or(f64::NAN, dist);
            let at = match setup.offset {
                Offset::On | Offset::Reversed => truth[q],
                Offset::Off => placed.point,
            };
            let sigma = map.jacobian(at).map_or(f64::NAN, |j| sigma_min(&j));
            let optimality = match (&value, map.jacobian(point)) {
                (Some(v), Some(j)) => {
                    let r: [f64; 9] = std::array::from_fn(|k| v[k] - goal[k]);
                    optimality(&j, &r)
                }
                _ => f64::NAN,
            };
            let mut x = seed;
            for _ in 0..4 {
                let (Some(v), Some(j)) = (map.value(x), map.jacobian(x)) else {
                    break;
                };
                let r: [f64; 9] = std::array::from_fn(|k| v[k] - target[k]);
                let d =
                    |a: &[f64; 9], b: &[f64; 9]| a.iter().zip(b).map(|(p, q)| p * q).sum::<f64>();
                let (a, b, c) = (d(&j[0], &j[0]), d(&j[0], &j[1]), d(&j[1], &j[1]));
                let (g1, g2) = (d(&j[0], &r), d(&j[1], &r));
                let det = a * c - b * b;
                if det.is_nan() || det <= 0.0 {
                    break;
                }
                x = [
                    x[0] - (c * g1 - b * g2) / det,
                    x[1] - (a * g2 - b * g1) / det,
                ];
            }
            Row {
                cpu_point: x,
                truth: truth[q],
                point,
                node,
                reversed,
                residual2,
                node_distance,
                cpu_distance: cpu.map_or(f64::NAN, |f| f.distance),
                best_distance: exhaustive.map_or(f64::NAN, |f| f.distance),
                residual,
                place_point: placed.point,
                place_residual: placed.residual,
                placed: placed.status == Status::Placed,
                sigma_min: sigma,
                optimality,
            }
        })
        .collect()
}

/// The measurement at `setup`: the fragment's answer, read back from the GPU, beside the CPU's, per sample; `None`
/// for `gpu` runs the CPU's side alone.
pub fn measure(
    setup: &Setup,
    gpu: Option<(&wgpu::Device, &wgpu::Queue)>,
) -> Result<Vec<Row>, String> {
    let mut scene = match setup.depth {
        None => Scene::lattice(setup.chart, [setup.side, setup.side], 10)?,
        Some(d) => {
            let c0 = 1u64 << (d - 1);
            let half = u64::from(setup.side / 2);
            let cells: Vec<[u64; 2]> = (0..setup.side)
                .flat_map(|j| (0..setup.side).map(move |i| [i, j]))
                .map(|ij| ij.map(|k| c0 + u64::from(k) - half))
                .collect();
            Scene::new(setup.chart, [setup.side, setup.side], 1, d, &cells)?
        }
    };
    debug_assert_eq!(scene.uniforms, uniforms(setup.chart));
    Ok(match setup.chart {
        DecodeChart::Latent => measure_of::<Latent<f32>>(setup, &mut scene, gpu),
        DecodeChart::ShapeSphere => measure_of::<ShapeSphere<f32>>(setup, &mut scene, gpu),
        DecodeChart::InvariantLE => measure_of::<InvariantLE<f32>>(setup, &mut scene, gpu),
        other => return Err(format!("{other:?} is not a first-slice chart")),
    })
}

/// The latent chart's `Φ` at f64: its eight latent coordinates `z` at `(u, v)`, at the DECODE preset's parameters.
pub fn latent_z(u: f64, v: f64) -> [f64; 8] {
    use kernel::chart::Chart;
    use kernel::stage::decode::UniformChart;
    let chart = Latent::<f32>::from_uniform(&uniforms(DecodeChart::Latent).chart);
    chart.map::<f64>(u, v).z.z
}
