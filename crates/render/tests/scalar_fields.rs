//! The nodes on the shape direction and the special configurations (`shaders/wgsl/frag/map/`, `frag/source/site_*`),
//! each drawn on the device over configurations of its own masses. Pass criteria, written before the runs:
//!
//! - `scalar_field_sources`: every node, at each setting listed, is its CPU twin (`render::colour::scalar_field`) at
//!   every sample, within [`TOL_ANGLE`], or [`TOL_SITE`] for the nodes on the special configurations. A sample whose
//!   twin changes between directions [`TOL_ANGLE`] of a turn apart is on a step's edge and is left out; at least half
//!   are compared. Control: the twin with the setting beside it.
//! - `a_missing_direction_or_mass_draws_no_value`: every map given a direction that is no number, every node on the
//!   masses given a mass of 0 for each body in turn, and the slope of a value that is no number draw exactly what such
//!   a value draws. Control: a direction that is a number.
//! - `a_landmark_is_where_its_configuration_is_read`: each landmark source gives the direction the read side reads off
//!   that very configuration, three bodies placed so, within [`TOL_SITE`] a component. Control: Euler's configurations
//!   with the middle body half way.
//! - `the_gradient_is_the_derivative`: 0 exactly for a constant value and a constant colour; ½ sin θ for the height and
//!   ½√(1 − n_x²) for ½(1 + n_x), whose gradient two fixed axes lose at the equator, within [`TOL_GRADIENT`]; and the
//!   twin's for every harmonic. Control: the derivative at twice the scale.
//! - `a_custom_node_reads_its_input_elsewhere`: a node of one's own that calls `upstream` at −n̂ draws the height there.
//!   Control: the height at n̂.

use render::assemble::{Kind, Node, Occupant, Stain};
use render::colour::scalar_field::{self as twin, Direction};
use validation::golden_scene::{render_stain, row_scene, Colouring, Scene};
use validation::gpu::GpuHarness;
use validation::negative_control;

/// 4096 ulp of an angle up to π, over 2π, what WGSL allows `atan2`, and half as much again; over π, as the polar angle
/// is, WGSL allows 3.1e-4.
const TOL_ANGLE: f64 = 2.5e-4;
/// 80 times the f32 step at 1: a direction read from f32 positions, a square root, a log and an exp.
const TOL_SITE: f64 = 1.0e-5;
/// Two and a half times the f32 step at 1 over the default step in radians: a difference of rounded values over it.
const TOL_GRADIENT: f64 = 1.5e-3;

const SAMPLES: u32 = 96;

type Params = Vec<(&'static str, f64)>;

/// A sample's masses and places.
type Configuration = ([f64; 3], [[f64; 2]; 3]);

/// The direction of a configuration, from the mass-weighted Jacobi vectors.
fn direction((m, r): Configuration) -> Direction {
    let inner = m[0] + m[1];
    let a = (m[0] * m[1] / inner).sqrt();
    let b = (m[2] * inner / (inner + m[2])).sqrt();
    let rho = [0, 1].map(|k| a * (r[1][k] - r[0][k]));
    let lambda = [0, 1].map(|k| b * (r[2][k] - (m[0] * r[0][k] + m[1] * r[1][k]) / inner));
    let (p, l) = (
        rho[0] * rho[0] + rho[1] * rho[1],
        lambda[0] * lambda[0] + lambda[1] * lambda[1],
    );
    [
        (p - l) / (p + l),
        2.0 * (rho[0] * lambda[0] + rho[1] * lambda[1]) / (p + l),
        2.0 * (rho[0] * lambda[1] - rho[1] * lambda[0]) / (p + l),
    ]
}

/// Numbers in [0, 1) from a fixed seed.
fn numbers() -> impl FnMut() -> f64 {
    let mut x = 0x9e37_79b9_7f4a_7c15_u64;
    move || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// Masses whose ratios reach 100, as f32 holds them, their sum 1: the read side's shape map takes it so.
fn masses(next: &mut impl FnMut() -> f64) -> [f64; 3] {
    let m = [0; 3].map(|_| 10f64.powf(-2.0 * next()));
    let total: f64 = m.iter().sum();
    m.map(|m| f64::from((m / total) as f32))
}

/// Bodies anywhere in a square, the first at equal masses.
fn anywhere() -> Vec<Configuration> {
    let mut next = numbers();
    (0..SAMPLES)
        .map(|i| {
            let m = masses(&mut next);
            let m = if i == 0 {
                [f64::from(1.0f32 / 3.0); 3]
            } else {
                m
            };
            (
                m,
                [0; 3].map(|_| [0; 2].map(|_| f64::from((2.0 * next() - 1.0) as f32))),
            )
        })
        .collect()
}

fn scene(of: &[Configuration]) -> Scene {
    let mut s = row_scene("scalar_fields", of.len() as u32, Colouring::View("S"))
        .unwrap_or_else(|e| panic!("{e}"));
    for (i, (m, r)) in (0u32..).zip(of) {
        s.set
            .sample(i)
            .state(render::colour::outcome::code("escaped"))
            .r(r.map(|p| p.map(|v| v as f32)));
        let ic = s.set.ic(i);
        (ic.m0, ic.m1, ic.m2) = (m[0] as f32, m[1] as f32, m[2] as f32);
    }
    s
}

fn node(kind: Kind, occupant: Occupant, inputs: &[Option<usize>]) -> Node {
    Node {
        kind,
        occupant,
        inputs: inputs.to_vec(),
    }
}

fn named(kind: Kind, name: &str, inputs: &[Option<usize>]) -> Node {
    node(kind, Occupant::Named(name.into()), inputs)
}

fn direction_source() -> Node {
    node(Kind::Source, Occupant::Field("n".into()), &[])
}

/// The picture of `nodes`, the last of them into `OUT`, one pixel a configuration; `params` go to every node that
/// declares them.
fn draw(
    h: &GpuHarness,
    mut nodes: Vec<Node>,
    params: &Params,
    of: &[Configuration],
) -> Vec<[f32; 3]> {
    let s = scene(of);
    nodes.push(node(Kind::Out, Occupant::None, &[Some(nodes.len() - 1)]));
    let stain = Stain::new(nodes).unwrap_or_else(|e| panic!("{e}"));
    let value = |_: usize, n: &str| params.iter().find(|p| p.0 == n).map(|p| vec![p.1]);
    let image = render_stain(h.device(), h.queue(), &stain, &s.set, &s.context, &value)
        .unwrap_or_else(|e| panic!("{e}"));
    let side = s.size().0 as usize / of.len();
    (0..of.len())
        .map(|i| {
            let [r, g, b, _] = image[i * side + side / 2];
            [r, g, b]
        })
        .collect()
}

/// `n` turned by `d` of a half turn from the pole and `d` of a turn round it.
fn turned(n: Direction, d: [f64; 2]) -> Direction {
    let (theta, phi) = (
        std::f64::consts::PI * (twin::polar(n) + d[0]),
        std::f64::consts::TAU * (twin::azimuth(n) + d[1]),
    );
    [
        theta.sin() * phi.cos(),
        theta.sin() * phi.sin(),
        theta.cos(),
    ]
}

/// The CPU's value of the node `name` at the one setting `at`.
fn expected(name: &str, at: f64, n: Direction, m: [f64; 3]) -> f64 {
    let k = at as u32;
    let sites = twin::physics(m);
    match name {
        "height" => twin::height(n),
        "polar_angle" => twin::polar(n),
        "azimuth" => twin::azimuth(n),
        "stability" => twin::stability(n, m),
        "harmonic" => 0.5 + 0.5 * twin::harmonic(k, n),
        "waves" => twin::waves(n, at),
        "noise" => twin::noise(n, at),
        "checkers" => twin::checkers(n, k),
        "latitude_stripes" => twin::latitude_stripes(n, k),
        "longitude_stripes" => twin::longitude_stripes(n, k),
        "truchet" => twin::truchet(n, k),
        "nearness" => twin::nearness(n, twin::lagrange(m, true)),
        "site_margin" => twin::site_margin(
            n,
            match k {
                0 => &sites[..3],
                1 => &sites[3..6],
                2 => &sites[6..],
                _ => &sites,
            },
        ),
        other => panic!("no twin of {other}"),
    }
}

/// Every node, its parameter and the values drawn.
fn cases() -> Vec<(&'static str, &'static str, Vec<f64>)> {
    let f = |v: &[f64]| v.to_vec();
    vec![
        ("height", "", f(&[0.0])),
        ("polar_angle", "", f(&[0.0])),
        ("azimuth", "", f(&[0.0])),
        ("stability", "", f(&[0.0])),
        (
            "harmonic",
            "harmonic",
            (0..twin::HARMONICS).map(f64::from).collect(),
        ),
        ("waves", "frequency", f(&[0.5, 6.0])),
        ("noise", "frequency", f(&[0.5, 6.0])),
        ("checkers", "frequency", f(&[1.0, 6.0, 7.0])),
        ("latitude_stripes", "frequency", f(&[1.0, 6.0, 7.0])),
        ("longitude_stripes", "frequency", f(&[1.0, 6.0, 7.0])),
        ("truchet", "frequency", f(&[1.0, 6.0, 7.0])),
        ("nearness", "", f(&[0.0])),
        ("site_margin", "sites", f(&[0.0, 1.0, 2.0, 3.0])),
    ]
}

/// Map `name` on the direction `source`, Nearness' place Lagrange's anticlockwise configuration.
fn on_direction(name: &str, source: Node) -> Vec<Node> {
    if name == "nearness" {
        let place = named(Kind::Source, "site_lagrange", &[]);
        return vec![source, place, named(Kind::Map, name, &[Some(0), Some(1)])];
    }
    vec![source, named(Kind::Map, name, &[Some(0)])]
}

/// Draws the nodes `keep` keeps against their twins, the twins' setting `beside` past the device's.
fn check_twins(keep: impl Fn(&str) -> bool, beside: f64) {
    let h = GpuHarness::new().expect("a GPU device");
    let of = anywhere();
    for (name, param, values) in cases().into_iter().filter(|c| keep(c.0)) {
        for at in values {
            let got = draw(
                &h,
                on_direction(name, direction_source()),
                &vec![(param, at)],
                &of,
            );
            let tol = match name {
                "stability" | "site_margin" | "nearness" | "height" => TOL_SITE,
                _ => TOL_ANGLE,
            };
            let (mut compared, mut far) = (0, 0f64);
            for (g, c) in got.iter().zip(&of) {
                let n = direction(*c);
                let at = at + beside;
                let want = expected(name, at, n, c.0);
                let d = TOL_ANGLE;
                let stepped = [
                    "checkers",
                    "latitude_stripes",
                    "longitude_stripes",
                    "truchet",
                ]
                .contains(&name);
                if stepped
                    && [[d, d], [d, -d], [-d, d], [-d, -d]]
                        .iter()
                        .any(|&d| expected(name, at, turned(n, d), c.0) != want)
                {
                    continue;
                }
                let off = (f64::from(g[0]) - want).abs();
                // The azimuth is a turn: 0 and 1 are one direction.
                let off = if name == "azimuth" {
                    off.min(1.0 - off)
                } else {
                    off
                };
                assert!(
                    off <= tol,
                    "{name} at {param} {at}, {c:?}: {} for {want}",
                    g[0]
                );
                compared += 1;
                far = far.max(off);
            }
            println!("{name} {param} {at}: {compared} compared, {far:.1e} of {tol:.1e}");
            assert!(compared >= SAMPLES / 2, "{name}: {compared} compared");
        }
    }
}

#[test]
fn scalar_field_sources() {
    check_twins(|_| true, 0.0);
}

negative_control!(
    scalar_field_sources,
    "a twin of the next frequency",
    expected = "checkers at frequency",
    check_twins(|n| n == "checkers", 1.0)
);

/// A direction that is no number, or north.
fn direction_of(missing: bool) -> Node {
    let v = if missing {
        "canonical_nan()"
    } else {
        "0.0, 0.0, 1.0, 0.0"
    };
    let text = format!("fn source(ctx: Ctx) -> Field {{ return Field({v}); }}");
    node(Kind::Source, Occupant::Custom(text), &[])
}

/// Each body in turn without a mass: Euler's quintic is finite with one of them 0, and not with another.
const MASSLESS: [[f64; 3]; 3] = [[0.0, 0.5, 0.5], [0.5, 0.0, 0.5], [0.5, 0.5, 0.0]];

/// Every map on a direction, then every node that reads the masses at each of `masses`: whether each draws what a
/// value that is no number draws.
fn check_missing(missing: bool, masses: [[f64; 3]; 3]) {
    let h = GpuHarness::new().expect("a GPU device");
    let of: Vec<Configuration> = anywhere().into_iter().take(4).collect();
    let nan = "fn value(ctx: Ctx) -> f32 { return canonical_nan(); }";
    let nothing = || node(Kind::Map, Occupant::Custom(nan.into()), &[Some(0)]);
    let invalid = draw(&h, vec![direction_source(), nothing()], &vec![], &of);
    let check = |name: &str, nodes: Vec<Node>, of: &[Configuration]| {
        assert_eq!(draw(&h, nodes, &vec![], of), invalid, "{name} drew a value");
    };
    for (name, ..) in cases() {
        check(name, on_direction(name, direction_of(missing)), &of);
    }
    for m in masses {
        let massless: Vec<Configuration> = of.iter().map(|c| (m, c.1)).collect();
        for name in ["stability", "site_margin"] {
            check(name, on_direction(name, direction_of(false)), &massless);
        }
        for name in ["site_collision", "site_euler", "site_lagrange"] {
            let nodes = vec![
                named(Kind::Source, name, &[]),
                named(Kind::Map, "height", &[Some(0)]),
            ];
            check(name, nodes, &massless);
        }
    }
    let slope = named(Kind::Map, "gradient_size", &[Some(1), None]);
    check(
        "gradient_size",
        vec![direction_source(), nothing(), slope],
        &of,
    );
}

#[test]
fn a_missing_direction_or_mass_draws_no_value() {
    check_missing(true, MASSLESS);
}

negative_control!(
    a_missing_direction_or_mass_draws_no_value,
    "a direction that is a number",
    expected = "height drew a value",
    check_missing(false, MASSLESS)
);

/// The configuration of landmark `i` of [`twin::physics`]'s order at masses `m`, the outer bodies of a collinear one 1
/// and `x` from the middle one.
fn configuration(i: usize, m: [f64; 3], x: impl Fn(f64, f64, f64) -> f64) -> Configuration {
    let mut r = [[0.0; 2]; 3];
    match i {
        0..=2 => r[i] = [0.6, 0.8],
        3..=5 => {
            let j = i - 3;
            let (a, c) = ((j + 1) % 3, (j + 2) % 3);
            r[a] = [-1.0, 0.0];
            r[c] = [x(m[a], m[j], m[c]), 0.0];
        }
        _ => {
            let side = if i == 6 { 1.0 } else { -1.0 };
            r[1] = [1.0, 0.0];
            r[2] = [0.5, side * 0.75f64.sqrt()];
        }
    }
    (m, r)
}

/// The three components of what arrives, onto [0, 1].
const COMPONENTS: &str =
    "fn colour(ctx: Ctx) -> vec3<f32> { return 0.5 * ctx.inputs[0].xyz + 0.5; }";

fn check_landmarks(of: std::ops::Range<usize>, x: fn(f64, f64, f64) -> f64) {
    let h = GpuHarness::new().expect("a GPU device");
    let shown = |source: Node| {
        vec![
            source,
            node(Kind::Map, Occupant::Custom(COMPONENTS.into()), &[Some(0)]),
        ]
    };
    let mut worst = 0f64;
    for i in of {
        let mut next = numbers();
        let of: Vec<Configuration> = (0..SAMPLES)
            .map(|_| configuration(i, masses(&mut next), x))
            .collect();
        let (name, param, at) = match i {
            0..=2 => ("site_collision", "pair", 2 - i),
            3..=5 => ("site_euler", "middle", i - 3),
            _ => ("site_lagrange", "turn", i - 6),
        };
        let params = vec![(param, at as f64)];
        let placed = draw(&h, shown(named(Kind::Source, name, &[])), &params, &of);
        let read = draw(&h, shown(direction_source()), &params, &of);
        for ((p, r), c) in placed.iter().zip(&read).zip(&of) {
            let n = direction(*c);
            for k in 0..3 {
                let p = 2.0 * f64::from(p[k]) - 1.0;
                let off = (p - (2.0 * f64::from(r[k]) - 1.0)).abs();
                worst = worst.max(off).max((p - n[k]).abs());
                assert!(
                    off <= TOL_SITE && (p - n[k]).abs() <= TOL_SITE,
                    "landmark {i}, {c:?}: component {k} {p}, read {}, {}",
                    2.0 * r[k] - 1.0,
                    n[k]
                );
            }
        }
    }
    println!("the farthest component {worst:.1e} of {TOL_SITE:.1e}");
}

#[test]
fn a_landmark_is_where_its_configuration_is_read() {
    check_landmarks(0..8, twin::euler_ratio);
}

negative_control!(
    a_landmark_is_where_its_configuration_is_read,
    "the middle body half way between the others",
    expected = "landmark 3",
    check_landmarks(3..6, |_, _, _| 1.0)
);

/// The gradient of the value of the nodes `before` as the device draws it with nothing clipped at `full`.
fn drawn_gradient(h: &GpuHarness, mut before: Vec<Node>, params: &Params) -> Vec<f64> {
    before.push(named(
        Kind::Map,
        "gradient_size",
        &[Some(before.len() - 1), None],
    ));
    let mut params = params.clone();
    params.push(("full", FULL));
    draw(h, before, &params, &anywhere())
        .iter()
        .map(|g| f64::from(g[0]) * FULL)
        .collect()
}

const FULL: f64 = 8.0;
/// The gradient node's declared step.
const STEP: f64 = 0.0002;

fn check_gradient(scale: f64) {
    let h = GpuHarness::new().expect("a GPU device");
    for constant in ["number", "colour"] {
        let got = drawn_gradient(&h, vec![named(Kind::Constant, constant, &[])], &vec![]);
        assert!(
            got.iter().all(|&g| g == 0.0),
            "a constant {constant}: {got:?}"
        );
    }
    let along_x = |n: Direction| 0.5 * (1.0 - n[0] * n[0]).sqrt();
    let check = |name: &str, params: Params, want: &dyn Fn(Direction) -> f64| {
        let nodes = vec![direction_source(), named(Kind::Map, name, &[Some(0)])];
        let got = drawn_gradient(&h, nodes, &params);
        let mut far = 0f64;
        for (g, c) in got.iter().zip(anywhere()) {
            let n = direction(c);
            let want = scale * want(n);
            far = far.max((g - want).abs());
            assert!(
                (g - want).abs() <= TOL_GRADIENT,
                "the gradient of {name} {params:?} at {n:?}: {g} for {want}"
            );
        }
        println!("{name} {params:?}: {far:.1e} of {TOL_GRADIENT:.1e}");
    };
    check("height", vec![], &|n| 0.5 * (1.0 - n[2] * n[2]).sqrt());
    check("harmonic", vec![("harmonic", 2.0)], &along_x);
    for k in 0..twin::HARMONICS {
        let of = |n: Direction| [0.5 * twin::harmonic(k, n); 3];
        check("harmonic", vec![("harmonic", f64::from(k))], &|n| {
            FULL * twin::gradient(&of, n, STEP, FULL)
        });
    }
}

#[test]
fn the_gradient_is_the_derivative() {
    check_gradient(1.0);
}

negative_control!(
    the_gradient_is_the_derivative,
    "the derivative of twice the height",
    expected = "the gradient of height",
    check_gradient(2.0)
);

/// The value wired in at the direction opposite.
const OPPOSITE: &str = "// @input v\n// @port v \"Value\" accepts value required\n\
    fn value(ctx: Ctx) -> f32 {\n    var at = ctx;\n    at.sample.n = -ctx.sample.n;\n    return upstream(at).x;\n}\n";

fn check_opposite(of: fn(Direction) -> Direction) {
    let h = GpuHarness::new().expect("a GPU device");
    let nodes = vec![
        direction_source(),
        named(Kind::Map, "height", &[Some(0)]),
        node(Kind::Map, Occupant::Custom(OPPOSITE.into()), &[Some(1)]),
    ];
    for (g, c) in draw(&h, nodes, &vec![], &anywhere()).iter().zip(anywhere()) {
        let want = twin::height(of(direction(c)));
        assert!(
            (f64::from(g[0]) - want).abs() <= TOL_SITE,
            "the height elsewhere: {} for {want}",
            g[0]
        );
    }
}

#[test]
fn a_custom_node_reads_its_input_elsewhere() {
    check_opposite(|n| n.map(|v| -v));
}

negative_control!(
    a_custom_node_reads_its_input_elsewhere,
    "the height at the sample's own direction",
    expected = "the height elsewhere",
    check_opposite(|n| n)
);
