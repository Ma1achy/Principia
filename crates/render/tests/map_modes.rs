//! The map nodes that read their wire (`shaders/wgsl/frag/map/`), each drawn on the device against its CPU twin
//! (`render::colour::map_modes`), and what a wire into them and into `OUT` does. Pass criteria, written before the runs:
//!
//! - For every node, each setting listed and every input of [`INPUTS`], every channel of the picture is within [`TOL`]
//!   of the twin's (within [`TOL_ANGLE`] for the angle, whose `atan2` WGSL allows 4096 ulp). The inputs hold NaN, both
//!   infinities, a negative number, both signs of zero, values past both ends of the range and a set inside it, none within
//!   rounding of the edge of a band.
//! - Every sphere pattern, and every harmonic, at each input lifted to a direction, is within [`TOL_ANGLE`] of its twin.
//! - An input that is not finite, and a negative one on the log curve, draws the invalid colour exactly: through a ramp,
//!   through a value map into a ramp, and through a value map into `OUT`.
//! - Control of each: the twin with one setting moved a little differs from the device's picture by more than the
//!   tolerance.
//! - A value wired into `OUT` draws as grey, all three channels that value; a scalar field wired into `OUT` is a problem
//!   on `OUT`, and the picture is the flat mid-grey. Each is the other's control.
//! - A computed value wires into the ports that accept one and is a problem on any other field port.

use render::assemble::{self, params, Declaration, Kind, Node, Occupant, PortType, Stain, Uniform};
use render::colour::field_ramp::Reads;
use render::colour::stain_lib::SiteKernel;
use render::colour::{map_modes, site_blend, stain_lib};
use validation::golden_scene::{render_stain, row_scene, Colouring, Scene};
use validation::gpu::GpuHarness;
use validation::negative_control;

/// Per channel, linear RGB: 200 times the f32 step at 1, for the few `pow`s and `exp2`s each node takes.
const TOL: f64 = 2.4e-5;
/// 4096 ulp of an angle up to π, over 2π.
const TOL_ANGLE: f64 = 2.5e-4;

const INPUTS: [[f32; 2]; 32] = [
    [f32::NAN, 0.3],
    [f32::INFINITY, 0.3],
    [f32::NEG_INFINITY, 0.3],
    [-1.1, 0.0],
    [0.0, 0.0],
    [-0.0, 0.0],
    [1.0e-6, 2.0e-6],
    [0.01, -0.02],
    [0.07, 0.4],
    [0.13, -0.7],
    [0.21, 0.9],
    [0.29, -0.1],
    [0.38, 0.38],
    [0.46, -0.46],
    [0.54, 0.05],
    [0.61, 0.8],
    [0.72, -0.3],
    [0.79, 0.61],
    [0.88, -0.88],
    [0.97, 0.2],
    [1.02, 0.0],
    [1.3, 0.7],
    [2.1, -1.0],
    [3.0, 4.0],
    [5.0, -2.0],
    [7.0, 1.0],
    [11.0, -3.0],
    [14.0, 6.0],
    [-0.4, 0.3],
    [-0.7, -0.6],
    [-2.5, 1.5],
    [-9.0, -9.0],
];

const SOURCE: &str =
    "fn source(ctx: Ctx) -> vec4<f32> { return vec4<f32>(ctx.sample.S, ctx.sample.theta, 0.0, 0.0); }";
/// The first input's own channels as a colour, for the nodes that take one.
const PAINT: &str = "fn colour(ctx: Ctx) -> vec3<f32> {\n    let v = ctx.inputs[0].xy;\n    if (!is_finite(v.x)) { return vec3<f32>(0.0); }\n    return clamp(vec3<f32>(v.x, v.y, 0.5 - v.x), vec3<f32>(0.0), vec3<f32>(1.0));\n}";

type Settings = Vec<(&'static str, Vec<f64>)>;

fn node(kind: Kind, occupant: Occupant, inputs: &[Option<usize>]) -> Node {
    Node {
        kind,
        occupant,
        inputs: inputs.to_vec(),
    }
}

/// The shipped map `name` made at `settings`: its baked parameters written into its code.
fn made(name: &str, settings: &Settings) -> String {
    let shipped = render::registry::named(Kind::Map, name).unwrap_or_else(|e| panic!("{e}"));
    let d = Declaration::parse(&shipped.source).unwrap_or_else(|e| panic!("{e}"));
    for (n, _) in settings {
        assert!(d.uniforms.iter().any(|u| u.name == *n), "{name} has no {n}");
    }
    let baked: Vec<&Uniform> = d.uniforms.iter().filter(|u| u.is_baked()).collect();
    let value = |u: &Uniform| {
        settings
            .iter()
            .find(|(n, _)| *n == u.name)
            .map_or_else(|| u.default.clone(), |(_, v)| v.clone())
    };
    params::specialise(&shipped.source, &baked, &value).unwrap_or_else(|e| panic!("{e}"))
}

fn scene() -> Scene {
    let mut s = row_scene("map_modes", INPUTS.len() as u32, Colouring::View("S"))
        .unwrap_or_else(|e| panic!("{e}"));
    for (i, [x, y]) in (0u32..).zip(INPUTS) {
        s.set
            .sample(i)
            .state(render::colour::outcome::code("escaped"))
            .S(x)
            .theta(y);
    }
    s
}

/// The picture of the stain's nodes `maps` after the source, one pixel an input.
fn draw(h: &GpuHarness, nodes: Vec<Node>, settings: &Settings) -> Vec<[f32; 3]> {
    let s = scene();
    let stain = Stain::new(nodes).unwrap_or_else(|e| panic!("{e}"));
    let image = render_stain(
        h.device(),
        h.queue(),
        &stain,
        &s.set,
        &s.context,
        &|_, n| {
            settings
                .iter()
                .find(|(name, _)| *name == n)
                .map(|(_, v)| v.clone())
        },
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let (w, _) = s.size();
    let tile = w as usize / INPUTS.len();
    (0..INPUTS.len())
        .map(|i| {
            let [r, g, b, _] = image[i * tile + tile / 2];
            [r, g, b]
        })
        .collect()
}

/// The source into the map `name`, straight into `OUT`; a node that takes a colour has [`PAINT`] before it.
fn one(h: &GpuHarness, name: &str, settings: &Settings) -> Vec<[f32; 3]> {
    let text = made(name, settings);
    let takes_colour = matches!(name, "lightness_of" | "lightness_range");
    let mut nodes = vec![node(Kind::Source, Occupant::Custom(SOURCE.into()), &[])];
    if takes_colour {
        nodes.push(node(Kind::Map, Occupant::Custom(PAINT.into()), &[Some(0)]));
    }
    let mut inputs = vec![Some(nodes.len() - 1)];
    if takes_colour {
        // A map of a colour has a field port after it, which these two never read.
        inputs.push(None);
    }
    nodes.push(node(Kind::Map, Occupant::Custom(text), &inputs));
    nodes.push(node(Kind::Out, Occupant::None, &[Some(nodes.len() - 1)]));
    draw(h, nodes, settings)
}

fn invalid() -> [f64; 3] {
    stain_lib::invalid_colour_default()
}

fn grey(v: Option<f64>) -> [f64; 3] {
    v.map_or_else(invalid, |v| [v; 3])
}

fn reads() -> Reads {
    Reads {
        u_range: [-1.0, 3.0],
        horizon_steps: 10_000,
    }
}

/// The direction the sphere pattern's test draws at an input: the input lifted off the equator.
const LIFTED: &str = "fn source(ctx: Ctx) -> vec4<f32> { return vec4<f32>(normalize(vec3<f32>(ctx.sample.S, ctx.sample.theta, 0.7)), 0.0); }";

fn lifted(v: [f32; 2]) -> [f64; 3] {
    let [x, y] = v.map(f64::from);
    let r = (x * x + y * y + 0.49).sqrt();
    [x / r, y / r, 0.7 / r]
}

/// Whether every sphere pattern is its twin, the twin's drawn at `frequency` for the device's 6. A parity within
/// [`TOL_ANGLE`] · 6 of a step's edge is left out: the angle's own error decides it.
fn check_patterns(frequency: u32) {
    let h = GpuHarness::new().expect("a GPU device");
    for pattern in 0..9u32 {
        for harmonic in if pattern == 6 { 0..9u32 } else { 2..3 } {
            let settings: Settings = vec![
                ("pattern", vec![f64::from(pattern)]),
                ("frequency", vec![6.0]),
                ("harmonic", vec![f64::from(harmonic)]),
            ];
            let nodes = vec![
                node(Kind::Source, Occupant::Custom(LIFTED.into()), &[]),
                node(
                    Kind::Map,
                    Occupant::Custom(made("sphere_pattern", &settings)),
                    &[Some(0)],
                ),
                node(Kind::Out, Occupant::None, &[Some(1)]),
            ];
            let got = draw(&h, nodes, &settings);
            let (mut compared, mut far) = (0, 0.0_f64);
            for (g, v) in got.iter().zip(INPUTS).skip(3) {
                let n = lifted(v);
                let edge = map_modes::polar_azimuth(n)
                    .iter()
                    .any(|a| (a * 6.0 - (a * 6.0).round()).abs() < 6.0 * TOL_ANGLE);
                if edge && (3..6).contains(&pattern) {
                    continue;
                }
                let want = map_modes::sphere_pattern(pattern, frequency, harmonic, n);
                let d = (f64::from(g[0]) - want).abs();
                // The azimuth is a turn: 0 and 1 are one direction.
                let d = if pattern == 2 { d.min(1.0 - d) } else { d };
                assert!(
                    d <= TOL_ANGLE,
                    "pattern {pattern}, harmonic {harmonic}, input {v:?}: {} for {want}",
                    g[0]
                );
                compared += 1;
                far = far.max(d);
            }
            println!("pattern {pattern}, harmonic {harmonic}: {far:e} of {TOL_ANGLE:e}");
            assert!(compared >= 20, "pattern {pattern}: {compared} inputs");
        }
    }
}

#[test]
fn every_sphere_pattern_is_its_twin() {
    check_patterns(6);
}

negative_control!(
    every_sphere_pattern_is_its_twin,
    "the twin at another frequency",
    expected = "pattern 3",
    check_patterns(7)
);

/// What the twin of `name` gives at `v` with `settings`.
fn twin(name: &str, settings: &Settings, v: [f32; 2]) -> [f64; 3] {
    let shipped = render::registry::named(Kind::Map, name).unwrap_or_else(|e| panic!("{e}"));
    let d = Declaration::parse(&shipped.source).unwrap_or_else(|e| panic!("{e}"));
    let get = |n: &str| -> Option<Vec<f64>> {
        settings
            .iter()
            .find(|(k, _)| *k == n)
            .map(|(_, v)| v.clone())
            .or_else(|| {
                d.uniforms
                    .iter()
                    .find(|u| u.name == n)
                    .map(|u| u.default.clone())
            })
    };
    let one = |n: &str| get(n).unwrap_or_else(|| panic!("{name} has no {n}"))[0];
    let [x, y] = v.map(f64::from);
    let both = x.is_finite() && y.is_finite();
    let place = || {
        let (c, p) = map_modes::placing(&get).unwrap_or_else(|e| panic!("{e}"));
        map_modes::place(x, &c, p, reads())
    };
    let painted = || {
        if x.is_finite() {
            [x, y, 0.5 - x].map(|c| c.clamp(0.0, 1.0))
        } else {
            [0.0; 3]
        }
    };
    match name {
        "colour_ramp" => place().map_or_else(invalid, |t| {
            let ramp = map_modes::ramps()[one("ramp") as usize];
            map_modes::ramp(ramp, t).unwrap_or_else(|| stain_lib::gradient(&STOPS, t))
        }),
        "value_curve" => grey(place().map(|t| stain_lib::monotone_cubic(&POINTS, t))),
        "value_bands" => grey(place().map(|t| map_modes::band(t, one("bands") as u32))),
        "palette" if !x.is_finite() || x < 0.0 => invalid(),
        "palette" => {
            let swatches: &[[f64; 3]] = if one("swatches") == 1.0 {
                &SWATCHES
            } else {
                &[]
            };
            map_modes::palette_colour(x as u32, one("classes") as u32, swatches)
        }
        "class_value" => grey(
            x.is_finite()
                .then(|| map_modes::class_value(x, one("classes") as u32)),
        ),
        "hue_wheel" if both => map_modes::hue_wheel([x, y], one("lightness_at"), one("chroma")),
        "two_channels" if both => {
            let (lo, hi) = (get("low").unwrap(), get("high").unwrap());
            map_modes::channels([x, y], [lo[0], lo[1]], [hi[0], hi[1]], one("pair") as u32)
        }
        "plane_blend" if both => stain_lib::site_blend_2d(
            [x, y],
            &SITES,
            &SWATCHES,
            one("sharpness"),
            KERNELS[one("nearness") as usize],
            [site_blend::Space::Oklab, site_blend::Space::Rgb][one("mean_in") as usize],
        ),
        "hue_wheel" | "two_channels" | "plane_blend" => invalid(),
        "angle_value" => grey(both.then(|| map_modes::angle_value([x, y]))),
        "length_value" => grey(both.then(|| map_modes::length_value([x, y], one("full")))),
        "lightness_of" => [map_modes::lightness_of(painted()); 3],
        "lightness_range" => {
            map_modes::lightness_range(painted(), one("low"), one("high"), one("fade") != 0.0)
        }
        other => panic!("no twin of {other}"),
    }
}

const KERNELS: [SiteKernel; 6] = [
    SiteKernel::Smooth,
    SiteKernel::Top2,
    SiteKernel::Top3,
    SiteKernel::Nearest,
    SiteKernel::Top4,
    SiteKernel::Top6,
];
const STOPS: [[f64; 4]; 3] = [
    [0.0, 0.1, 0.0, 0.4],
    [0.3, 0.9, 0.2, 0.1],
    [1.0, 0.2, 1.0, 0.6],
];
const POINTS: [[f64; 2]; 4] = [[0.0, 0.1], [0.25, 0.2], [0.6, 0.8], [1.0, 0.9]];
const SWATCHES: [[f64; 3]; 3] = [[0.7, 0.1, 0.05], [0.6, -0.1, 0.08], [0.5, 0.02, -0.15]];
const SITES: [[f64; 2]; 3] = [[1.0, 0.2], [-0.5, 0.9], [-0.4, -0.8]];

/// Items as a list uniform's value.
fn list<const N: usize>(items: &[[f64; N]]) -> Vec<f64> {
    items.iter().flatten().copied().collect()
}

/// Every node with the settings it is drawn at, and one setting moved a little for its control.
fn cases() -> Vec<(&'static str, Settings, Settings)> {
    let mut out: Vec<(&'static str, Settings, Settings)> = Vec::new();
    let mut add = |name, base: Settings, moved: (&'static str, Vec<f64>)| {
        let mut other = base.clone();
        other.retain(|(n, _)| *n != moved.0);
        other.push(moved);
        out.push((name, base, other));
    };
    let range = || ("u_range", vec![-1.0, 3.0]);
    // Each curve, on both polarities and each kind of end.
    let curves: [Settings; 7] = [
        vec![("compaction", vec![0.0]), ("scale", vec![1.0])],
        vec![
            ("compaction", vec![0.0]),
            ("scale", vec![1.0]),
            ("low_end", vec![0.0]),
            ("high_end", vec![0.0]),
            ("range", vec![0.1, 2.0]),
        ],
        vec![
            ("compaction", vec![0.0]),
            ("scale", vec![1.0]),
            ("symmetric", vec![1.0]),
            ("polarity", vec![1.0]),
        ],
        vec![("compaction", vec![1.0]), ("scale", vec![0.5])],
        vec![("compaction", vec![2.0]), ("scale", vec![0.83])],
        vec![("compaction", vec![3.0]), ("scale", vec![0.4])],
        vec![("compaction", vec![4.0]), ("scale", vec![1.0])],
    ];
    for c in curves {
        let flip = 1.0 - c.iter().find(|s| s.0 == "polarity").map_or(0.0, |s| s.1[0]);
        for name in ["colour_ramp", "value_curve", "value_bands"] {
            let mut s = c.clone();
            s.push(range());
            if name == "value_curve" {
                s.push(("points", list(&POINTS)));
            }
            add(name, s, ("polarity", vec![flip]));
        }
    }
    for k in 0..map_modes::ramps().len() {
        let mut s: Settings = vec![range(), ("ramp", vec![k as f64])];
        if map_modes::ramps()[k] == "gradient" {
            s.push((
                "colours",
                [0.0, 0.0]
                    .into_iter()
                    .chain(STOPS.iter().flat_map(|&[p, r, g, b]| [r, g, b, p]))
                    .collect(),
            ));
        }
        add(
            "colour_ramp",
            s,
            ("ramp", vec![if k == 0 { 1.0 } else { 0.0 }]),
        );
    }
    add(
        "value_bands",
        vec![range(), ("bands", vec![3.0])],
        ("bands", vec![4.0]),
    );
    add(
        "palette",
        vec![("classes", vec![8.0])],
        ("classes", vec![5.0]),
    );
    add(
        "palette",
        vec![("classes", vec![20.0])],
        ("classes", vec![8.0]),
    );
    add(
        "palette",
        vec![
            ("swatches", vec![1.0]),
            ("classes", vec![8.0]),
            ("colours", list(&SWATCHES)),
        ],
        ("swatches", vec![0.0]),
    );
    add(
        "class_value",
        vec![("classes", vec![8.0])],
        ("classes", vec![9.0]),
    );
    add(
        "hue_wheel",
        vec![("chroma", vec![0.13]), ("lightness_at", vec![0.74])],
        ("chroma", vec![0.131]),
    );
    for pair in 0..3u32 {
        add(
            "two_channels",
            vec![
                ("pair", vec![f64::from(pair)]),
                ("low", vec![-0.5, -1.0]),
                ("high", vec![1.5, 1.0]),
            ],
            ("high", vec![1.52, 1.0]),
        );
    }
    add("angle_value", vec![], ("", vec![]));
    add(
        "length_value",
        vec![("full", vec![2.0])],
        ("full", vec![2.02]),
    );
    add("lightness_of", vec![], ("", vec![]));
    for fade in 0..2u32 {
        add(
            "lightness_range",
            vec![
                ("low", vec![0.4]),
                ("high", vec![0.7]),
                ("fade", vec![f64::from(fade)]),
            ],
            ("low", vec![0.41]),
        );
    }
    // The levels the wrong way round.
    add(
        "lightness_range",
        vec![("low", vec![0.7]), ("high", vec![0.4]), ("fade", vec![1.0])],
        ("low", vec![0.71]),
    );
    for nearness in 0..KERNELS.len() {
        for mean_in in 0..2u32 {
            // The nearest site's colour does not depend on the sharpness.
            let moved = if nearness == 3 {
                ("nearness", vec![0.0])
            } else {
                ("sharpness", vec![4.1])
            };
            add(
                "plane_blend",
                vec![
                    ("nearness", vec![nearness as f64]),
                    ("sharpness", vec![4.0]),
                    ("mean_in", vec![f64::from(mean_in)]),
                    ("sites", list(&SITES)),
                    ("colours", list(&SWATCHES)),
                ],
                moved,
            );
        }
    }
    out
}

/// The largest difference of any channel of any input between the device's picture and the twin.
fn worst(got: &[[f32; 3]], name: &str, settings: &Settings, twisted: bool) -> (f64, usize) {
    let mut worst = (0.0, 0);
    for (i, (g, v)) in got.iter().zip(INPUTS).enumerate() {
        let mut want = twin(name, settings, v);
        if twisted {
            want = want.map(|w| w * 1.01);
        }
        for (g, w) in g.iter().zip(want) {
            let d = (f64::from(*g) - w).abs();
            // A NaN in the picture is the worst there is.
            if d > worst.0 || d.is_nan() {
                worst = (if d.is_nan() { f64::INFINITY } else { d }, i);
            }
        }
    }
    worst
}

/// Whether every node's picture is its twin's; with `moved`, the twin's of a setting moved a little instead, and each
/// must then fail.
fn check_twins(moved: bool) {
    let h = GpuHarness::new().expect("a GPU device");
    let mut hidden = Vec::new();
    for (name, settings, other) in cases() {
        let got = one(&h, name, &settings);
        let tol = if name == "angle_value" {
            TOL_ANGLE
        } else {
            TOL
        };
        // A node with no setting to move has its twin scaled instead.
        let nothing = other.iter().any(|s| s.0.is_empty());
        let (d, i) = match (moved, nothing) {
            (true, false) => worst(&got, name, &other, false),
            (twisted, _) => worst(&got, name, &settings, twisted),
        };
        if moved {
            if d <= tol {
                hidden.push(format!("{name} {settings:?}"));
            }
            continue;
        }
        assert!(
            d <= tol,
            "{name} {settings:?}: input {:?} is {d:e} from its twin, over {tol:e}",
            INPUTS[i]
        );
        println!("{name}: {d:e} of {tol:e}");
    }
    if moved {
        assert!(
            hidden.is_empty(),
            "settings no input tells apart: {hidden:?}"
        );
        panic!("every node differs from the twin moved a little");
    }
}

#[test]
fn every_map_is_its_twin() {
    check_twins(false);
}

negative_control!(
    every_map_is_its_twin,
    "the twin of every node with one setting moved a little",
    expected = "every node differs from the twin moved a little",
    check_twins(true)
);

/// The value map `name` into a second node or into `OUT`: the first three inputs, not finite, draw the invalid colour.
fn check_invalid(first: usize) {
    let h = GpuHarness::new().expect("a GPU device");
    let settings: Settings = vec![("u_range", vec![0.0, 1.0])];
    let want = invalid().map(|c| c as f32);
    for name in ["value_curve", "value_bands"] {
        for ramp in [false, true] {
            let mut nodes = vec![
                node(Kind::Source, Occupant::Custom(SOURCE.into()), &[]),
                node(
                    Kind::Map,
                    Occupant::Custom(made(name, &settings)),
                    &[Some(0)],
                ),
            ];
            if ramp {
                nodes.push(node(
                    Kind::Map,
                    Occupant::Custom(made("colour_ramp", &settings)),
                    &[Some(1)],
                ));
            }
            nodes.push(node(Kind::Out, Occupant::None, &[Some(nodes.len() - 1)]));
            let got = draw(&h, nodes, &settings);
            for (i, g) in got.iter().enumerate().skip(first).take(3) {
                assert_eq!(*g, want, "{name}, ramp {ramp}: input {:?}", INPUTS[i]);
            }
        }
    }
}

#[test]
fn a_value_that_is_none_draws_invalid() {
    check_invalid(0);
}

negative_control!(
    a_value_that_is_none_draws_invalid,
    "finite inputs taken as not finite",
    expected = "input",
    check_invalid(12)
);

/// `text` wired into `OUT` is a problem there, or, where `grey`, draws as grey.
fn check_out(kind: Kind, grey: bool) {
    let mut nodes = vec![node(Kind::Source, Occupant::Custom(SOURCE.into()), &[])];
    if kind == Kind::Map {
        let text = made("length_value", &Vec::new());
        nodes.push(node(Kind::Map, Occupant::Custom(text), &[Some(0)]));
    }
    nodes.push(node(Kind::Out, Occupant::None, &[Some(nodes.len() - 1)]));
    let out = nodes.len() - 1;
    let problems = Stain::new(nodes.clone())
        .unwrap_or_else(|e| panic!("{e}"))
        .problems()
        .to_vec();
    let h = GpuHarness::new().expect("a GPU device");
    let got = draw(&h, nodes, &Vec::new());
    if grey {
        assert_eq!(problems, [], "a value into OUT is no problem");
        for (i, (g, v)) in got.iter().zip(INPUTS).enumerate().skip(3) {
            let want = map_modes::length_value(v.map(f64::from), 1.0);
            assert!(
                g.iter().all(|c| (f64::from(*c) - want).abs() <= TOL),
                "input {i}: {g:?} is no grey of {want}"
            );
        }
    } else {
        assert_eq!(
            problems
                .iter()
                .map(|p| (p.node, p.port, p.wants, p.got))
                .collect::<Vec<_>>(),
            [(out, 0, PortType::Vec3, PortType::Field)],
            "a scalar into OUT is a problem on OUT"
        );
        assert!(got.iter().all(|g| *g == got[0]), "a flat picture");
    }
}

#[test]
fn a_value_into_out_is_grey() {
    check_out(Kind::Map, true);
}

negative_control!(
    a_value_into_out_is_grey,
    "a scalar field into OUT",
    expected = "a value into OUT is no problem",
    check_out(Kind::Source, true)
);

#[test]
fn a_scalar_into_out_is_a_problem_there() {
    check_out(Kind::Source, false);
}

negative_control!(
    a_scalar_into_out_is_a_problem_there,
    "a value into OUT",
    expected = "a scalar into OUT is a problem on OUT",
    check_out(Kind::Map, false)
);

/// Whether a computed value into the map `name` is no problem exactly where `taken`.
fn check_value_wire(taken: &[&str]) {
    let shipped = [
        "colour_ramp",
        "value_curve",
        "value_bands",
        "palette",
        "class_value",
        "hue_wheel",
        "two_channels",
        "angle_value",
        "length_value",
        "plane_blend",
    ];
    for name in shipped {
        let nodes = vec![
            node(Kind::Source, Occupant::Custom(SOURCE.into()), &[]),
            node(
                Kind::Map,
                Occupant::Named("length_value".into()),
                &[Some(0)],
            ),
            node(Kind::Map, Occupant::Named(name.into()), &[Some(1)]),
            node(Kind::Out, Occupant::None, &[Some(2)]),
        ];
        let stain = Stain::new(nodes).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            stain.problems().is_empty(),
            taken.contains(&name),
            "a value into {name}: {:?}",
            stain.problems()
        );
        assemble::assemble(&stain, assemble::Tier::FULL).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
}

#[test]
fn a_value_wires_into_the_maps_of_a_number() {
    check_value_wire(&["colour_ramp", "value_curve", "value_bands"]);
}

negative_control!(
    a_value_wires_into_the_maps_of_a_number,
    "a hue wheel said to take a number",
    expected = "a value into hue_wheel",
    check_value_wire(&["colour_ramp", "value_curve", "value_bands", "hue_wheel"])
);
