//! Chart position's colour node on the device: `chart_position_result.wgsl` drawn over a table of fields, against its
//! CPU twin `render::chart_position::result_colour_with` at the same node settings.
//!
//! **Criteria, written before the runs.** Over 16 settings (the default on the plane, the sphere and the simplex; the
//! Torus at 2 and 8 across; along x and out from the centre; the Palette by index and by golden angle on the plane, its
//! latitude × longitude and Fibonacci cells on the sphere and its triangles on the simplex; the flat and the sphere's
//! Site blend; the squashed square; two layers over the default), each drawn at 64 seeded points, a point is kept when
//! the twin's colour moves by at most 0.01 in each linear channel at `10⁻⁵` from it in the draw's
//! parameters (a tile, band or cell edge is a
//! jump, and f32 may sit on either side of it). Every kept point agrees within `5·10⁻⁴` in each linear channel (f32
//! `exp`, cube and sRGB transfer against f64, the Site blend draw's bound), and each setting keeps at least half its
//! points. The control reads the two layers in the opposite order on the CPU, and must fail.
//!
//! **Left axes and the View frame, written before the run.** On the plane, 36 fields with an axis at `±EDGE` (each side
//! of each axis with the other axis finite, and the four corners), 16 View-frame fields (`z = 1`) with an axis at
//! `±EDGE` and 16 without, under 7 settings (the default, and again with the View window's `y` half-width negative; the
//! Palette's squares and hexagons by index at 8 across; brick by golden angle; a checkerboard at 8 across; the squashed
//! square by index). On the simplex, the same 36 left fields under 3 settings (the default; triangles by index; stripes
//! along x by golden angle). A point is kept as above, moving only its finite axes. Every kept point agrees within
//! `5·10⁻⁴`, a NaN counting as a miss, and each setting keeps at least half its points. The plane's control puts back
//! an inset of `10⁻⁹`, which f32 rounds away on the + side; the simplex's forms the masses from the raw field. Each
//! must fail.

use render::assemble::{self, Kind, Node, Occupant, Stain, Tier};
use render::chart_position::slot::NodeParams;
use render::chart_position::{code, result_colour_with, Quotient, Settings, Status, EDGE};
use validation::negative_control;

const NODE: &str = include_str!("../shaders/wgsl/frag/colour/chart_position_result.wgsl");
const POINTS: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(feature = "controls"), allow(dead_code))]
enum Fault {
    None,
    /// The CPU twin reads the layers in the opposite order.
    Reversed,
    /// The shader's left-axis inset is `10⁻⁹`, which f32 rounds away on the + side.
    TinyInset,
    /// The shader forms the simplex's masses from the raw field.
    RawMasses,
}

/// The node's text with each of `values` as its uniform's default.
fn node_text(values: &[(&str, f64)]) -> String {
    let mut text = NODE.to_owned();
    for (name, value) in values {
        let key = format!("// @uniform {name}: ");
        let line = text
            .lines()
            .find(|l| l.starts_with(&key))
            .unwrap_or_else(|| panic!("the node has no uniform `{name}`"))
            .to_owned();
        let (head, rest) = line.split_once(" = ").expect("a default");
        let range = rest.find(" [").map_or("", |at| &rest[at..]);
        let shown = if head.ends_with("u32") {
            format!("{}", *value as u32)
        } else {
            format!("{value:?}")
        };
        text = text.replace(&line, &format!("{head} = {shown}{range}"));
    }
    text
}

/// A source drawing `fields[x]` at pixel `x`.
fn source(fields: &[[f32; 4]]) -> String {
    let items: Vec<String> = fields
        .iter()
        .map(|f| {
            let w = f.map(|x| format!("bitcast<f32>({}u)", x.to_bits()));
            format!("vec4<f32>({}, {}, {}, {})", w[0], w[1], w[2], w[3])
        })
        .collect();
    format!(
        "fn source(ctx: Ctx) -> Field {{\n    var table = array<vec4<f32>, {}>({});\n    return table[min(u32(ctx.frag_xy.x), {}u)];\n}}\n",
        fields.len(),
        items.join(", "),
        fields.len() - 1
    )
}

fn stain(source: &str, colour: &str) -> Stain {
    let node = |kind, occupant, inputs: &[Option<usize>]| Node {
        kind,
        occupant,
        inputs: inputs.to_vec(),
    };
    Stain::new(vec![
        node(Kind::Source, Occupant::Custom(source.to_owned()), &[]),
        node(Kind::Map, Occupant::Custom(colour.to_owned()), &[Some(0)]),
        node(
            Kind::Combiner,
            Occupant::Named("multiply".into()),
            &[Some(1), None],
        ),
        node(Kind::Out, Occupant::None, &[Some(2)]),
    ])
    .unwrap_or_else(|e| panic!("no stain: {e}"))
}

mod gpu {
    use super::*;
    use ledger::gen::prelude;
    use render::pipeline_cache::{block_layout, encode};
    use validation::gpu::{BindingKind, GpuHarness};

    /// The stain drawn one pixel per field: each pixel's linear colour.
    pub fn draw(gpu: &GpuHarness, fields: &[[f32; 4]], colour: &str) -> Vec<[f32; 3]> {
        let fragment = assemble::assemble(&stain(&source(fields), colour), Tier::FULL)
            .unwrap_or_else(|e| panic!("no fragment: {e}"));
        let entry = "\n@fragment\nfn qa_shade(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<u32> {\n    \
                     var ctx: Ctx;\n    ctx.frag_xy = pos.xy;\n    return vec4<u32>(bitcast<vec3<u32>>(shade(ctx)), 0u);\n}\n";
        let module = fragment.source.clone() + entry;
        let mut kinds = vec![BindingKind::Uniform];
        kinds.extend(fragment.uniforms.iter().map(|_| BindingKind::Uniform));
        let kernel = gpu
            .fragment(&module, "qa_shade", &[&kinds], fields.len() as u32, 1)
            .unwrap_or_else(|e| panic!("the fragment does not compile to a draw: {e}"));
        let blocks: Vec<Vec<u32>> = fragment
            .uniforms
            .iter()
            .map(|block| {
                let (offsets, size) = block_layout(&block.uniforms);
                let mut bytes = vec![0u8; size as usize];
                for (u, &at) in block.uniforms.iter().zip(&offsets) {
                    let value = encode(u.ty, &u.default);
                    bytes[at as usize..at as usize + value.len()].copy_from_slice(&value);
                }
                bytes
                    .chunks(4)
                    .map(|w| u32::from_le_bytes([w[0], w[1], w[2], w[3]]))
                    .collect()
            })
            .collect();
        let prelude_words = prelude::uniform_words(0);
        let mut group: Vec<&[u32]> = vec![&prelude_words];
        group.extend(blocks.iter().map(|w| &w[..]));
        kernel
            .draw(&[&group])
            .unwrap_or_else(|e| panic!("the fragment does not draw: {e}"))
            .iter()
            .map(|px| [px[0], px[1], px[2]].map(f32::from_bits))
            .collect()
    }
}

/// splitmix64's next value in `[0, 1)`.
fn rng(seed: u64) -> impl FnMut() -> f64 {
    let mut state = seed;
    move || {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        (z >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// A field on `q` at `t`, two numbers in `[0, 1)`, and its neighbour moved by `d` along each.
fn field(q: Quotient, t: [f64; 2], d: [f64; 2]) -> [f32; 4] {
    let (a, b) = (t[0] + d[0], t[1] + d[1]);
    match q {
        Quotient::Sphere => {
            let z = 2.0 * b - 1.0;
            let r = (1.0 - z * z).max(0.0).sqrt();
            let th = std::f64::consts::TAU * a;
            let n = [r * th.cos(), r * th.sin(), z].map(|x| x as f32);
            [n[0], n[1], n[2], code(Status::On, q)]
        }
        Quotient::Simplex => [a as f32, b as f32, 0.0, code(Status::On, q)],
        Quotient::Plane => [
            (-1.0 + 3.0 * a) as f32,
            (-1.0 + 3.0 * b) as f32,
            0.0,
            code(Status::On, q),
        ],
    }
}

/// A setting: its name, the quotient it is drawn on and the node's values.
type Setting = (&'static str, Quotient, Vec<(&'static str, f64)>);

fn settings() -> Vec<Setting> {
    use Quotient::*;
    let layers = vec![
        ("layer1_pattern", 1.0),
        ("layer2_pattern", 2.0),
        ("layer2_colour", 1.0),
    ];
    vec![
        ("default, plane", Plane, vec![]),
        ("default, sphere", Sphere, vec![]),
        ("default, simplex", Simplex, vec![]),
        ("Torus 2 across", Plane, vec![("gradient", 1.0)]),
        (
            "Torus 8 across",
            Plane,
            vec![("gradient", 1.0), ("repeats", 5.0)],
        ),
        ("along x", Plane, vec![("gradient", 2.0)]),
        ("out from the centre", Plane, vec![("gradient", 4.0)]),
        (
            "Palette hexagons, index",
            Plane,
            vec![("base", 2.0), ("tiling", 1.0)],
        ),
        (
            "Palette brick, golden",
            Plane,
            vec![("base", 2.0), ("tiling", 3.0), ("swatches", 1.0)],
        ),
        (
            "Palette lat × lon",
            Sphere,
            vec![("base", 2.0), ("tiling", 6.0)],
        ),
        (
            "Palette Fibonacci",
            Sphere,
            vec![("base", 2.0), ("tiling", 7.0)],
        ),
        (
            "Palette triangles",
            Simplex,
            vec![("base", 2.0), ("tiling", 2.0)],
        ),
        ("flat Site blend", Plane, vec![("base", 1.0)]),
        ("sphere Site blend", Sphere, vec![("base", 1.0)]),
        (
            "squashed square",
            Plane,
            vec![("base", 2.0), ("spacing", 1.0)],
        ),
        ("grid then checkerboard", Plane, layers),
    ]
}

fn check(fault: Fault) {
    let gpu = validation::gpu::GpuHarness::new().expect("a GPU device");
    let window = Settings::default().window;
    for (name, q, values) in settings() {
        let text = node_text(&values);
        let mut params = NodeParams::from_values(&|n: &str| {
            values.iter().find(|(k, _)| *k == n).map(|(_, v)| vec![*v])
        });
        if fault == Fault::Reversed {
            params.layers.swap(0, 1);
        }
        let cpu = |f: [f32; 4]| -> [f32; 3] {
            result_colour_with(f, &params, &window, [0.0; 3], [0.0; 3]).expect("a colour")
        };
        let mut next = rng(0x5EED_6448 ^ name.len() as u64);
        let points: Vec<[f64; 2]> = (0..POINTS).map(|_| [next(), next()]).collect();
        let fields: Vec<[f32; 4]> = points.iter().map(|&t| field(q, t, [0.0; 2])).collect();
        let drawn = gpu::draw(&gpu, &fields, &text);
        let (mut kept, mut worst) = (0, 0.0f64);
        for (i, &t) in points.iter().enumerate() {
            let here = cpu(fields[i]);
            let d = 1e-5;
            let interior = [[d, 0.0], [-d, 0.0], [0.0, d], [0.0, -d]].iter().all(|&o| {
                let there = cpu(field(q, t, o));
                (0..3).all(|k| (there[k] - here[k]).abs() <= 0.01)
            });
            if !interior {
                continue;
            }
            kept += 1;
            for k in 0..3 {
                worst = worst.max(f64::from((drawn[i][k] - here[k]).abs()));
            }
        }
        println!("{name}: {kept} of {POINTS} points kept, worst linear difference {worst:.2e}");
        assert!(
            kept * 2 >= POINTS,
            "{name}: only {kept} of {POINTS} points away from an edge"
        );
        assert!(
            worst <= 5e-4,
            "{name}: the device differs from the CPU twin by {worst:.2e}"
        );
    }
}

/// A left or View-frame field on `q` (the plane or the simplex): each axis `Some(±1)` for a left side or `None` for the
/// finite `t`.
fn edge_field(
    q: Quotient,
    left: [Option<f32>; 2],
    view: bool,
    t: [f64; 2],
    d: [f64; 2],
) -> [f32; 4] {
    let axis = |k: usize| match left[k] {
        Some(side) => side * EDGE,
        None if q == Quotient::Simplex => (t[k] + d[k]) as f32,
        None => (-1.0 + 3.0 * (t[k] + d[k])) as f32,
    };
    let status = if left.iter().any(Option::is_some) {
        Status::Left
    } else {
        Status::On
    };
    [
        axis(0),
        axis(1),
        if view { 1.0 } else { 0.0 },
        code(status, q),
    ]
}

/// The node's View window flipped in `y`, in its text and for the twin.
const WINDOW_LINE: &str = "// @uniform window: vec4<f32> = (0.5, 0.5, 0.5, 0.5)";
const FLIPPED_LINE: &str = "// @uniform window: vec4<f32> = (0.5, 0.5, 0.5, -0.5)";

fn check_edges(fault: Fault, q: Quotient) {
    let gpu = validation::gpu::GpuHarness::new().expect("a GPU device");
    let mut cases: Vec<([Option<f32>; 2], bool)> = Vec::new();
    for side in [1.0, -1.0] {
        for _ in 0..8 {
            cases.push(([Some(side), None], false));
            cases.push(([None, Some(side)], false));
        }
        for other in [1.0, -1.0] {
            cases.push(([Some(side), Some(other)], false));
        }
        if q == Quotient::Plane {
            for _ in 0..4 {
                cases.push(([Some(side), None], true));
                cases.push(([None, Some(side)], true));
            }
        }
    }
    if q == Quotient::Plane {
        cases.extend((0..16).map(|_| ([None, None], true)));
    }
    let settings: Vec<(&str, Vec<(&str, f64)>)> = if q == Quotient::Simplex {
        vec![
            ("default", vec![]),
            (
                "Palette triangles, index",
                vec![("base", 2.0), ("tiling", 2.0)],
            ),
            (
                "Palette stripes along x, golden",
                vec![("base", 2.0), ("tiling", 4.0), ("swatches", 1.0)],
            ),
        ]
    } else {
        vec![
            ("default", vec![]),
            ("default, View window flipped in y", vec![]),
            (
                "Palette squares, index, 8 across",
                vec![("base", 2.0), ("tiles", 2.0)],
            ),
            (
                "Palette hexagons, index, 8 across",
                vec![("base", 2.0), ("tiling", 1.0), ("tiles", 2.0)],
            ),
            (
                "Palette brick, golden",
                vec![("base", 2.0), ("tiling", 3.0), ("swatches", 1.0)],
            ),
            (
                "checkerboard 8 across",
                vec![
                    ("layer1_pattern", 2.0),
                    ("layer1_n", 2.0),
                    ("layer1_opacity", 1.0),
                ],
            ),
            (
                "squashed square, index",
                vec![("base", 2.0), ("spacing", 1.0)],
            ),
        ]
    };
    for (name, values) in settings {
        let mut text = node_text(&values);
        let mut window = Settings::default().window;
        if name.contains("flipped") {
            assert!(text.contains(WINDOW_LINE), "the node's window line moved");
            text = text.replace(WINDOW_LINE, FLIPPED_LINE);
            window.half[1] = -window.half[1];
        }
        if fault == Fault::TinyInset {
            let line = "const CPS_EDGE_INSET: f32 = 1.52587890625e-5;";
            assert!(text.contains(line), "the shader's inset line moved");
            text = text.replace(line, "const CPS_EDGE_INSET: f32 = 1.0e-9;");
        }
        if fault == Fault::RawMasses {
            let line = "let uv = vec2<f32>(cps_simplex_edge(f.x), cps_simplex_edge(f.y));";
            assert!(text.contains(line), "the shader's simplex edge line moved");
            text = text.replace(line, "let uv = f.xy;");
        }
        let params = NodeParams::from_values(&|n: &str| {
            values.iter().find(|(k, _)| *k == n).map(|(_, v)| vec![*v])
        });
        let cpu = |f: [f32; 4]| -> [f32; 3] {
            result_colour_with(f, &params, &window, [0.0; 3], [0.0; 3]).expect("a colour")
        };
        let mut next = rng(0xED6E ^ name.len() as u64);
        let points: Vec<[f64; 2]> = cases.iter().map(|_| [next(), next()]).collect();
        let fields: Vec<[f32; 4]> = cases
            .iter()
            .zip(&points)
            .map(|(&(left, view), &t)| edge_field(q, left, view, t, [0.0; 2]))
            .collect();
        let drawn = gpu::draw(&gpu, &fields, &text);
        let (mut kept, mut worst) = (0, 0.0f64);
        for (i, (&(left, view), &t)) in cases.iter().zip(&points).enumerate() {
            let here = cpu(fields[i]);
            let d = 1e-5;
            let interior = [[d, 0.0], [-d, 0.0], [0.0, d], [0.0, -d]]
                .iter()
                .filter(|o| (0..2).all(|k| o[k] == 0.0 || left[k].is_none()))
                .all(|&o| {
                    let there = cpu(edge_field(q, left, view, t, o));
                    (0..3).all(|k| (there[k] - here[k]).abs() <= 0.01)
                });
            if !interior {
                continue;
            }
            kept += 1;
            for k in 0..3 {
                // A NaN from the device counts as the widest difference: f64::max would drop it.
                let diff = f64::from((drawn[i][k] - here[k]).abs());
                worst = if diff.is_nan() {
                    f64::INFINITY
                } else {
                    worst.max(diff)
                };
            }
        }
        let n = cases.len();
        println!("left and View frame, {q:?}, {name}: {kept} of {n} points kept, worst linear difference {worst:.2e}");
        assert!(
            kept * 2 >= n,
            "{name}: only {kept} of {n} points away from an edge"
        );
        assert!(
            worst <= 5e-4,
            "{name}: the device differs from the CPU twin by {worst:.2e}"
        );
    }
}

#[test]
fn left_and_view_frame_points_match_the_twin() {
    check_edges(Fault::None, Quotient::Plane);
}

negative_control!(
    left_and_view_frame_points_match_the_twin,
    "an inset of 10⁻⁹, which f32 rounds away on the + side, must fail",
    expected = "the device differs from the CPU twin",
    check_edges(Fault::TinyInset, Quotient::Plane)
);

#[test]
fn left_simplex_points_match_the_twin() {
    check_edges(Fault::None, Quotient::Simplex);
}

negative_control!(
    left_simplex_points_match_the_twin,
    "the masses formed from the raw field on the device must fail",
    expected = "the device differs from the CPU twin",
    check_edges(Fault::RawMasses, Quotient::Simplex)
);

#[test]
fn chart_position_result_matches_the_twin() {
    check(Fault::None);
}

negative_control!(
    chart_position_result_matches_the_twin,
    "the twin reading the layers in the opposite order must fail",
    expected = "the device differs from the CPU twin",
    check(Fault::Reversed)
);
