//! Contours on the decode. Each test's pass criterion is written above it, before it was run. The reference is the
//! field's own march, one pixel at a time ([`Marcher::decoded`]), so nothing here checks the contour's decode against
//! itself.

use kernel::generated::links::Defaults;
use render::lines::model::{Levels, LineRef, ReadAt};
use validation::negative_control;

use super::*;
use crate::computed_axes::EdgeAxis;
use crate::contract::sim_config::{ChartId, ChartTilt, Mapping, TiltMap};
use crate::field::Marcher;
use crate::outcome_presets::Preset;
use crate::path::blend::{ChartLeaves, LatentLeaves};
use crate::path::BlendPath;
use crate::quadtree::{Quad, QuadAddress};

const WHOLE: [f64; 4] = [0.0, 0.0, 1.0, 1.0];

fn set(expr: &str, levels: &[f64]) -> ContourSet {
    ContourSet {
        name: expr.to_owned(),
        visible: true,
        expr: expr.to_owned(),
        read_at: ReadAt::StartingState,
        levels: Levels::List(levels.to_vec()),
        log_spacing: false,
        follow_view: false,
        line: LineRef::named("contour"),
    }
}

/// The latent key on a plane whose numbers f32 holds exactly, tilted into every block.
fn latent_sim(z0: [f64; 8], q1: [f64; 8], q2: [f64; 8]) -> SimConfig {
    let mut sim = crate::first_slice::Quad {
        chart: kernel::chart::Latent {
            z0: z0.map(|x| x as f32),
            q1: q1.map(|x| x as f32),
            q2: q2.map(|x| x as f32),
        },
        window: Window::SQUARE,
        size: [1, 1],
    }
    .sim_key();
    sim.horizon.t = 50.0;
    sim
}

fn latent_a() -> SimConfig {
    latent_sim(
        [0.25, 0.0, 0.125, -0.25, 0.0625, 0.0, 0.375, -0.25],
        [0.75, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.5],
    )
}

/// The picture's decode at the chart point `p`: a march of one pixel whose window is that point alone.
fn picture(sim: &SimConfig, p: [f64; 2]) -> DecodeWords {
    let mut key = sim.clone();
    key.chart.window = Window {
        centre: p,
        half: [0.0; 2],
    };
    let out = Marcher::new(&key, [1, 1], false)
        .expect("the key marches")
        .decoded(0)
        .expect("a decode");
    (out.ic, out.degenerate)
}

type DecodeWords = (Ic<f64>, Option<Degenerate>);

/// Whether the picture draws the pixel at `p` as no system: the label of its own march.
fn is_blank(sim: &SimConfig, p: [f64; 2]) -> bool {
    let mut key = sim.clone();
    key.chart.window = Window {
        centre: p,
        half: [0.0; 2],
    };
    key.horizon.t = 0.5;
    let march = Marcher::new(&key, [1, 1], false).expect("the key marches");
    march.sample(0).expect("a march").0.state == kernel::payload::STATE_DECODE_FAILED
}

fn read(source: &dyn Source, expr: &str, at: [f64; 2]) -> Option<f64> {
    let e = parse(expr).expect("the expression reads");
    let wanted = core::array::from_fn(|i| e.reads(i));
    let mut vars = [f64::NAN; VARIABLES];
    source
        .read(at, &wanted, &mut vars)
        .then(|| e.eval(&vars))
        .flatten()
}

// ── contour_expr ───────────────────────────────────────────────────────────────────────────────────────────────────
//
// Pass: at 9² points of the (L_z, E) preset, each example of the expression's page equals the same quantity written out
// here from the picture's decode, to 1e-12 relative; log of a negative has no value; and on the mass chart and the
// (L_z, E) chart shown past their squares, every pixel the picture draws as no system has no value, and there is at
// least one on each.

fn by_hand(ic: &Ic<f64>) -> [f64; 4] {
    let d = |i: usize, j: usize| {
        libm::sqrt((ic.r[i][0] - ic.r[j][0]).powi(2) + (ic.r[i][1] - ic.r[j][1]).powi(2))
    };
    let k: f64 = (0..3)
        .map(|i| (ic.p[i][0].powi(2) + ic.p[i][1].powi(2)) / (2.0 * ic.m[i]))
        .sum();
    let (r12, r13, r23) = (d(0, 1), d(0, 2), d(1, 2));
    let u = -(ic.m[0] * ic.m[1] / r12 + ic.m[0] * ic.m[2] / r13 + ic.m[1] * ic.m[2] / r23);
    let lz: f64 = (0..3)
        .map(|i| ic.r[i][0] * ic.p[i][1] - ic.r[i][1] * ic.p[i][0])
        .sum();
    let i: f64 = (0..3)
        .map(|i| ic.m[i] * (ic.r[i][0].powi(2) + ic.r[i][1].powi(2)))
        .sum();
    [
        k + u,
        ic.m[0] / ic.m[1],
        lz * lz / (2.0 * i * k),
        r12.min(r13).min(r23) / r12.max(r13).max(r23),
    ]
}

const EXAMPLES: [&str; 4] = [
    "E",
    "m1/m2",
    "Lz^2/(2*I*K)",
    "min(r12, r13, r23)/max(r12, r13, r23)",
];

/// A chart shown past its square, F3's Extend.
const PAST: [f64; 4] = [-0.25, -0.25, 1.25, 1.25];

/// The chart point of the point `at` of a figure showing [`PAST`].
fn past(at: [f64; 2]) -> [f64; 2] {
    [0, 1].map(|k| PAST[k] + at[k] * (PAST[k + 2] - PAST[k]))
}

/// What an expression gives at a point of the figure whose pixel decodes to the state.
type AtBlank = dyn Fn(&ChartSource, [f64; 2], &Ic<f64>) -> Option<f64>;

fn check_expr(examples: [&str; 4], at_blank: &AtBlank) {
    let sim = Preset::LzEnergy.sim();
    let source = ChartSource::new(&sim, WHOLE).unwrap();
    for k in 0..81 {
        let at = [(k % 9) as f64 / 10.0 + 0.1, (k / 9) as f64 / 10.0 + 0.1];
        let want = by_hand(&picture(&sim, at).0);
        for (expr, want) in examples.iter().zip(want) {
            let got = read(&source, expr, at).expect("a value");
            assert!(
                (got - want).abs() <= 1e-12 * want.abs().max(1e-3),
                "{expr} at {at:?} is {got}, the decode's {want}"
            );
        }
        let axes = ChartAxes::of(&sim).unwrap();
        let (h, want) = (read(&source, "h", at).unwrap(), axes.value(0, at));
        assert!(
            (h - want).abs() <= 1e-12,
            "h at {at:?} is {h}, the ruler's {want}"
        );
        assert_eq!(read(&source, "log(-K)", at), None, "log of a negative");
    }
    for sim in [Preset::RotatingSimplex.sim(), Preset::LzEnergy.sim()] {
        let source = ChartSource::new(&sim, PAST).unwrap();
        let mut blank = 0;
        for k in 0..256 {
            let at = [
                ((k % 16) as f64 + 0.5) / 16.0,
                ((k / 16) as f64 + 0.5) / 16.0,
            ];
            let p = past(at);
            if is_blank(&sim, p) {
                blank += 1;
                assert_eq!(
                    at_blank(&source, at, &picture(&sim, p).0),
                    None,
                    "a value on a pixel that is no system, at {at:?}"
                );
            }
        }
        assert!(blank > 0, "no pixel here is without a system");
    }
}

#[test]
fn contour_expr() {
    check_expr(EXAMPLES, &|source, at, _| read(source, "m1/m2", at));
}

negative_control!(
    contour_expr,
    "the expression evaluated on a not-a-system pixel's own decode",
    expected = "a value on a pixel that is no system",
    check_expr(EXAMPLES, &|_, _, ic| Some(ic.m[0] / ic.m[1])
        .filter(|x| x.is_finite()))
);

mod example_control {
    use super::*;

    negative_control!(
        contour_expr,
        "K read for E",
        expected = "the decode's",
        check_expr(["K", EXAMPLES[1], EXAMPLES[2], EXAMPLES[3]], &|_, _, _| {
            None
        })
    );
}

// ── contour_quantities ─────────────────────────────────────────────────────────────────────────────────────────────
//
// Pass, each within 1e-7 (a square root of f64's rounding, which Heron's formula and the law of cosines lose near a
// straight triangle): at 9² points of the (L_z, E) preset and of the free-fall plane, `α`, `area`, `virial`, the interior
// angles and the pair energies equal the same quantity by another formula; on the free-fall plane and the sphere `β` is
// the encode's `z_β + π/2`; and on the sphere `θ` and `φ` are the chart's own `2πs` and `π(1 − t)`.

const TURN: f64 = 2.0 * core::f64::consts::PI;

fn by_another_formula(ic: &Ic<f64>) -> Vec<(&'static str, f64)> {
    let [e, _, _, _] = by_hand(ic);
    let d = |i: usize, j: usize| libm::hypot(ic.r[i][0] - ic.r[j][0], ic.r[i][1] - ic.r[j][1]);
    let k = |p: [f64; 2], m: f64| (p[0].powi(2) + p[1].powi(2)) / (2.0 * m);
    let kinetic: f64 = (0..3).map(|i| k(ic.p[i], ic.m[i])).sum();
    let (r12, r13, r23) = (d(0, 1), d(0, 2), d(1, 2));
    let half = (r12 + r13 + r23) / 2.0;
    let heron = half * (half - r12) * (half - r13) * (half - r23);
    let opposite = |a: f64, b: f64, c: f64| {
        libm::acos(((a * a + b * b - c * c) / (2.0 * a * b)).clamp(-1.0, 1.0))
    };
    let pair = |i: usize, j: usize| {
        let whole = [ic.p[i][0] + ic.p[j][0], ic.p[i][1] + ic.p[j][1]];
        k(ic.p[i], ic.m[i]) + k(ic.p[j], ic.m[j])
            - k(whole, ic.m[i] + ic.m[j])
            - ic.m[i] * ic.m[j] / d(i, j)
    };
    let inertia: f64 = (0..3)
        .map(|i| ic.m[i] * (ic.r[i][0].powi(2) + ic.r[i][1].powi(2)))
        .sum();
    let rho = libm::sqrt(ic.m[0] * ic.m[1] / (ic.m[0] + ic.m[1])) * r12;
    vec![
        ("α", libm::acos((rho / libm::sqrt(inertia)).min(1.0))),
        ("area", libm::sqrt(heron.max(0.0))),
        ("virial", 2.0 * kinetic / (kinetic - e)),
        ("γ1", opposite(r12, r13, r23)),
        ("γ2", opposite(r12, r23, r13)),
        ("γ3", opposite(r13, r23, r12)),
        ("Eb12", pair(0, 1)),
        ("Eb13", pair(0, 2)),
        ("Eb23", pair(1, 2)),
    ]
}

fn check_quantities(named: &dyn Fn(&'static str) -> &'static str) {
    let near = |expr: &str, source: &ChartSource, at: [f64; 2], want: f64| {
        let got = read(source, expr, at).expect("a value");
        let off = (got - want).abs();
        assert!(off <= 1e-7, "{expr} at {at:?} is {got}, not {want}");
    };
    let points = || (0..81).map(|k| [(k % 9) as f64 / 10.0 + 0.1, (k / 9) as f64 / 10.0 + 0.07]);
    for sim in [Preset::LzEnergy.sim(), Preset::FreeFall.sim()] {
        let source = ChartSource::new(&sim, WHOLE).unwrap();
        for at in points() {
            for (name, want) in by_another_formula(&source.state(at).unwrap()) {
                near(named(name), &source, at, want);
            }
        }
    }
    for sim in [Preset::FreeFall.sim(), Preset::ShapeSphere.sim()] {
        let source = ChartSource::new(&sim, WHOLE).unwrap();
        for at in points() {
            let z = encode::<Defaults, f64>(&source.state(at).unwrap()).z.z[1];
            near("β", &source, at, z + TURN / 4.0);
        }
    }
    let source = ChartSource::new(&Preset::ShapeSphere.sim(), WHOLE).unwrap();
    // The chart's own π, which it takes at the type of its parameters, f32 in a key.
    let pi = f64::from(core::f32::consts::PI);
    for at in points() {
        near("θ", &source, at, 2.0 * pi * at[0]);
        near("φ", &source, at, pi * (1.0 - at[1]));
    }
}

#[test]
fn contour_quantities() {
    check_quantities(&|name| name);
}

negative_control!(
    contour_quantities,
    "two interior angles swapped",
    expected = ", not ",
    check_quantities(&|name| match name {
        "γ1" => "γ2",
        "γ2" => "γ1",
        _ => name,
    })
);

// ── contour_primitives ─────────────────────────────────────────────────────────────────────────────────────────────
//
// The plan is unclear here; chose this crate over `render` because the registry and the decode are the engine's.
//
// Pass, written before the run:
// - at 5² points of the (L_z, E) preset, the free-fall plane, the shape sphere and a latent plane, `[name]` of every
//   registered primitive with a forward is that forward of the picture's own decode, bit for bit, NaN where it has
//   none; a latent control's is the chart's own coordinate, within 1e-6;
// - on the free-fall plane the lines `[γ₀] = 30°, 60°` and `[γ₁] = 45°, 75°` are the rays at exactly those angles from
//   body 0 and body 1: at every vertex, at least 20 on each, body 2 is within 1e-9 of the ray in the decoded triangle,
//   and the plane's point within 1e-6 of the ray from `(∓½, 0)`, a few spacings of the f32 the chart decodes it at;
// - a row with no forward, the scored functionals of a run among them, is refused by name, as is a name not registered;
// - `[h]` is the registered row and `h` the chart's axis.

/// Where a point of the free-fall plane reads: its own axes.
fn plane_point(source: &ChartSource, at: Pt) -> [f64; 2] {
    ["h", "v"].map(|axis| read(source, axis, at).expect("an axis"))
}

fn check_primitives(read_as: &dyn Fn(&'static str) -> &'static str) {
    let latent = latent_a();
    let charts = [
        Preset::LzEnergy.sim(),
        Preset::FreeFall.sim(),
        Preset::ShapeSphere.sim(),
        latent,
    ];
    assert!(primitives().count() > 80, "{} rows", primitives().count());
    for sim in charts {
        let source = ChartSource::new(&sim, WHOLE).unwrap();
        for k in 0..25 {
            let at = [(k % 5) as f64 / 5.0 + 0.1, (k / 5) as f64 / 5.0 + 0.07];
            let ic = picture(&sim, sim.chart.window.at(at[0], at[1])).0;
            for name in primitives() {
                let got = read(&source, &format!("[{}]", read_as(name)), at);
                if LATENT_ROWS.contains(&name) {
                    let want = read(&source, name, at);
                    assert_eq!(got, want, "{name} is not the chart's own");
                    continue;
                }
                let forward = REGISTRY.row(name).unwrap().forward.unwrap();
                let want = Some(forward(&ic)).filter(|v| v.is_finite());
                assert_eq!(
                    got.map(f64::to_bits),
                    want.map(f64::to_bits),
                    "{name} at {at:?} is not its forward on the decode"
                );
            }
        }
    }
}

fn check_families(off: f64) {
    let source = ChartSource::new(&Preset::FreeFall.sim(), WHOLE).unwrap();
    for (expr, body, degrees) in [("[γ₀]", 0, [30.0, 60.0]), ("[γ₁]", 1, [45.0, 75.0])] {
        let levels = degrees.map(|d: f64| (d + off).to_radians());
        let drawn = lines(&source, &[set(expr, &levels)], [60, 60], &mut [None], None).remove(0);
        for want in degrees {
            let of_level = |l: &&Line| (l.level.to_degrees() - off - want).abs() < 1e-6;
            let points: Vec<Pt> = drawn
                .lines
                .iter()
                .filter(of_level)
                .flat_map(|l| l.points.iter().copied())
                .collect();
            assert!(points.len() >= 20, "{expr} = {want}°: {}", points.len());
            // How far a point `to` of the apex is from the ray at the angle `want` off `base`.
            let off_ray = |base: [f64; 2], to: [f64; 2]| {
                let (sin, cos) = (libm::sin(want.to_radians()), libm::cos(want.to_radians()));
                (cross(base, to).abs() * cos - dot(base, to) * sin).abs()
                    / libm::hypot(base[0], base[1])
            };
            for p in points {
                let r = source.state(p).expect("a system").r;
                let miss = off_ray(sub(r[1 - body], r[body]), sub(r[2], r[body]));
                assert!(miss <= 1e-9, "{expr} = {want}° is {miss} off its ray");
                let end = [-0.5, 0.5].map(|x| [x, 0.0]);
                let on_plane = sub(plane_point(&source, p), end[body]);
                let miss = off_ray(sub(end[1 - body], end[body]), on_plane);
                assert!(
                    miss <= 1e-6,
                    "{expr} = {want}° is {miss} off its ray of the plane"
                );
            }
        }
    }
}

#[test]
fn contour_primitives() {
    check_primitives(&|name| name);
    check_families(0.0);
    let rows = REGISTRY.rows();
    for row in rows.iter().filter(|r| r.forward.is_none()) {
        let refused = parse(&format!("[{}]", row.name)).expect_err("no forward to draw");
        assert!(refused.contains(row.name), "{refused}");
    }
    assert!(rows.iter().any(|r| r.name == "escape time t_end"));
    assert!(parse("[no such row]").is_err() && parse("[E").is_err());
    let names: std::collections::BTreeSet<_> = rows.iter().map(|r| r.name).collect();
    assert_eq!(names.len(), rows.len(), "two rows of one name");
    let [axis, row] = ["h", "[h]"].map(|e| parse(e).unwrap());
    assert_ne!(axis, row);
}

negative_control!(
    contour_primitives,
    "two interior angles swapped",
    expected = "is not its forward on the decode",
    check_primitives(&|name| match name {
        "γ₀" => "γ₁",
        "γ₁" => "γ₀",
        _ => name,
    })
);

mod family_control {
    use super::*;

    negative_control!(
        contour_primitives,
        "an angle off by 1°",
        expected = "off its ray",
        check_families(1.0)
    );
}

// ── contour_primitive_jumps ────────────────────────────────────────────────────────────────────────────────────────
//
// Pass, written before the run: of the primitives that jump, blow up or are constant on a chart, spread over their
// middle, every vertex reads its level back within 1e-9 of it or of 1; `I`, 1 but for rounding, has no line; and `ψ₀`,
// `a` and `φ₂ − φ₀` have at least 20 vertices.

/// A comparison that adds nothing: beside an expression, its jumps are lines.
const COMPARED: &str = " + 0*(E < E)";

/// `[name]` at five middle levels over `size` nodes of `sim`'s chart, `beside` written after it: that it has levels, at
/// least `least` vertices, and each at its level.
fn check_middle_of(sim: &SimConfig, name: &str, least: usize, size: [usize; 2], beside: &str) {
    let source = ChartSource::new(sim, WHOLE).unwrap();
    let mut of = set(&format!("[{name}]{beside}"), &[]);
    of.levels = Levels::Middle(5);
    let drawn = lines(&source, &[of], size, &mut [None], None).remove(0);
    assert_eq!(drawn.levels.len(), 5, "{name} has no levels to draw");
    let mut n = 0;
    for l in &drawn.lines {
        for p in &l.points {
            let got = read(&source, &format!("[{name}]"), *p).expect("a value");
            let off = (got - l.level).abs() / l.level.abs().max(1.0);
            assert!(off <= 1e-9, "a vertex of {name} = {} reads {got}", l.level);
            n += 1;
        }
    }
    assert!(n >= least, "{name}: {n} vertices");
}

fn check_jumps(beside: &str) {
    for (preset, name, least) in [
        (Preset::LzEnergy, "ψ₀", 20),
        (Preset::ShapeSphere, "φ₂ − φ₀", 20),
        (Preset::ShapeSphere, "a", 20),
        (Preset::ShapeSphere, "γ_λ", 0),
        (Preset::FreeFall, "γ_λ", 0),
    ] {
        check_middle_of(&preset.sim(), name, least, [60, 60], beside);
    }
    let source = ChartSource::new(&Preset::ShapeSphere.sim(), WHOLE).unwrap();
    let mut size = set(&format!("[I]{beside}"), &[]);
    size.levels = Levels::Middle(5);
    let drawn = lines(&source, &[size], [60, 60], &mut [None], None);
    assert!(drawn[0].lines.is_empty(), "the rounding of I is drawn");
}

#[test]
fn contour_primitive_jumps() {
    check_jumps("");
}

negative_control!(
    contour_primitive_jumps,
    "a jump taken for a line, as in an expression that compares",
    expected = "a vertex of ",
    check_jumps(COMPARED)
);

// ── contour_ratio_of_rounding ──────────────────────────────────────────────────────────────────────────────────────
//
// Pass, written before the run: on the Šuvakov plane and the Burrau θ × K plane `L_z` is 0 but for rounding, so
// `L_ρ/L_z` jumps between values of any size, some by less than a cell changes by. Over 120 × 90 nodes every vertex drawn
// reads its level back within 1e-9 of it or of 1.

fn check_ratio(preset: Preset, beside: &str) {
    check_middle_of(&preset.sim(), "L_ρ/L_z", 0, [120, 90], beside);
}

#[test]
fn contour_ratio_of_rounding() {
    check_ratio(Preset::SuvakovPlane, "");
    check_ratio(Preset::BurrauThetaK, "");
}

negative_control!(
    contour_ratio_of_rounding,
    "a jump taken for a line on the Šuvakov plane",
    expected = "a vertex of L_ρ/L_z",
    check_ratio(Preset::SuvakovPlane, COMPARED)
);

mod burrau_ratio_control {
    use super::*;

    negative_control!(
        contour_ratio_of_rounding,
        "a jump taken for a line on the Burrau plane",
        expected = "a vertex of L_ρ/L_z",
        check_ratio(Preset::BurrauThetaK, COMPARED)
    );
}

// ── contour_deep_middle ────────────────────────────────────────────────────────────────────────────────────────────
//
// Pass, written before the run: in the middle of the free-fall plane, over 400² nodes, five middle levels are each one
// line from side to side, as those of `h` are: of `[ξ]`, the plane's own coordinate, 1e-4 of the plane across, and of `[a]`
// 1e-11 across, but for its level in the pole at the middle. Both are made there from what is left of numbers of size 1,
// and move in steps of their rounding, which the deepest view makes a hundredth of a cell's change.

fn check_deep_middle(source_of: &dyn Fn(ChartSource, f64) -> Box<dyn Source>) {
    const NODES: usize = 400;
    let sim = Preset::FreeFall.sim();
    for (expr, width, whole) in [("h", 1e-4, 5), ("[ξ]", 1e-4, 5), ("[a]", 1e-11, 4)] {
        let (low, high) = (0.5 - 0.5 * width, 0.5 + 0.5 * width);
        let chart = ChartSource::new(&sim, [low, low, high, high]).unwrap();
        let source = source_of(chart, width);
        let mut of = set(expr, &[]);
        of.levels = Levels::Middle(5);
        let drawn = lines(&*source, &[of], [NODES, NODES], &mut [None], None);
        let lengths: Vec<_> = drawn[0].lines.iter().map(|l| l.points.len()).collect();
        assert_eq!(
            lengths,
            vec![NODES; whole],
            "the lines of {expr} are broken"
        );
    }
}

#[test]
fn contour_deep_middle() {
    check_deep_middle(&|s, _| Box::new(s));
}

/// A source whose primitives move in steps of the given size.
#[cfg(feature = "controls")]
struct Stepping(ChartSource, f64);

#[cfg(feature = "controls")]
impl Source for Stepping {
    fn read(&self, at: [f64; 2], wanted: &Wanted, out: &mut [f64; VARIABLES]) -> bool {
        let system = self.0.read(at, wanted, out);
        for x in &mut out[NAMES.len()..] {
            *x = libm::round(*x / self.1) * self.1;
        }
        system
    }
}

negative_control!(
    contour_deep_middle,
    "a ξ that jumps by most of a cell's change",
    expected = "the lines of [ξ] are broken",
    check_deep_middle(&|s, width| Box::new(Stepping(s, 7e-3 * width)))
);

// ── contour_unbroken ───────────────────────────────────────────────────────────────────────────────────────────────
//
// Pass, written before the run: each of five middle levels of a quantity that is a chart's own coordinate is one line from
// side to side: `[ξ]` on the free-fall plane and `[z_α]` on the shape sphere, in views where a level is the value at a
// node. The line then runs up a column of nodes, along edges whose whole change is one step of rounding, or passes a node
// so close that one side of the crossing has no room.

fn check_unbroken(source_of: &dyn Fn(ChartSource, f64) -> Box<dyn Source>) {
    let views = [
        (Preset::FreeFall, "[ξ]", [0.5, 0.5], 1e-2, [640, 480]),
        (Preset::FreeFall, "[ξ]", [0.5, 0.5], 1e-4, [1000, 700]),
        (Preset::FreeFall, "[ξ]", [0.5, 0.7], 1e-5, [1000, 700]),
        (Preset::FreeFall, "[ξ]", [0.5, 0.7], 1e-6, [400, 201]),
        (Preset::ShapeSphere, "[z_α]", [0.25, 0.5], 1e-6, [640, 480]),
    ];
    for (preset, expr, [u, v], width, nodes) in views {
        let half = 0.5 * width;
        let chart =
            ChartSource::new(&preset.sim(), [u - half, v - half, u + half, v + half]).unwrap();
        let mut of = set(expr, &[]);
        of.levels = Levels::Middle(5);
        let source = source_of(chart, width);
        let drawn = lines(&*source, &[of], nodes, &mut [None], None).remove(0);
        let pieces: Vec<_> = drawn
            .levels
            .iter()
            .map(|level| drawn.lines.iter().filter(|l| l.level == *level).count())
            .collect();
        assert_eq!(
            pieces, [1; 5],
            "a level of {expr} is broken: {width:e} {nodes:?}"
        );
    }
}

#[test]
fn contour_unbroken() {
    check_unbroken(&|s, _| Box::new(s));
}

negative_control!(
    contour_unbroken,
    "a ξ that jumps by most of a cell's change",
    expected = "a level of [ξ] is broken",
    check_unbroken(&|s, width| Box::new(Stepping(s, 4.3e-3 * width)))
);

// ── contour_seams ──────────────────────────────────────────────────────────────────────────────────────────────────
//
// Pass: on the shape sphere and the free-fall plane, over 40² and 121² nodes, every vertex of the lines `z_β = 0.3`,
// `β = 0.3 + π/2` and `θ = 4` reads its level back within 1e-9, away from where the angle is not defined (`sin α cos α`
// or `sin φ` below 0.05); at least 20 vertices of each are looked at; and `z_β`'s are as many as the same curve's in `β`.
// So as they are and with a comparison beside them, whose steps are lines.
// Control: no variable's jump known, with the comparison: without one the solve alone drops a jump.

/// Whether an angle of `source` has a direction at `at`.
fn defined(source: &dyn Source, at: Pt) -> bool {
    let sine = |expr: &str| {
        let x = read(source, expr, at).expect("a value");
        libm::sin(x) * libm::cos(x)
    };
    let phi = read(source, "φ", at).expect("a value");
    sine("α") >= 0.05 && libm::sin(phi) >= 0.05
}

fn check_seams(beside: &str, source_of: &dyn Fn(ChartSource) -> Box<dyn Source>) {
    for sim in [Preset::ShapeSphere.sim(), Preset::FreeFall.sim()] {
        let source = source_of(ChartSource::new(&sim, WHOLE).unwrap());
        let sets = [("z_β", 0.3), ("β", 0.3 + TURN / 4.0), ("θ", 4.0)]
            .map(|(angle, level)| (format!("{angle}{beside}"), level));
        for n in [40, 121] {
            let drawn = lines(
                &*source,
                &sets.each_ref().map(|(expr, level)| set(expr, &[*level])),
                [n, n],
                &mut [None; 3],
                None,
            );
            let counts: Vec<usize> = drawn
                .iter()
                .zip(&sets)
                .map(|(drawn, (expr, level))| {
                    let points = || drawn.lines.iter().flat_map(|l| l.points.iter().copied());
                    let looked: Vec<Pt> = points().filter(|p| defined(&*source, *p)).collect();
                    for p in &looked {
                        let got = read(&*source, expr, *p).expect("a value");
                        assert!(
                            (got - level).abs() <= 1e-9,
                            "a vertex of {expr} = {level} at {p:?} reads {got}"
                        );
                    }
                    assert!(looked.len() >= 20, "{expr}: {} vertices", looked.len());
                    looked.len()
                })
                .collect();
            assert_eq!(counts[0], counts[1], "z_β and β draw different curves");
        }
    }
}

#[test]
fn contour_seams() {
    for beside in ["", COMPARED] {
        check_seams(beside, &|s| Box::new(s));
    }
}

/// A source that says no variable jumps.
#[cfg(feature = "controls")]
struct Seamless(ChartSource);

#[cfg(feature = "controls")]
impl Source for Seamless {
    fn read(&self, at: [f64; 2], wanted: &Wanted, out: &mut [f64; VARIABLES]) -> bool {
        self.0.read(at, wanted, out)
    }

    fn jumps(&self, _: usize) -> bool {
        false
    }
}

negative_control!(
    contour_seams,
    "no jump known",
    expected = "a vertex of",
    check_seams(COMPARED, &|s| Box::new(Seamless(s)))
);

// ── contour_eval ───────────────────────────────────────────────────────────────────────────────────────────────────
//
// Pass: on the latent chart, the (L_z, E) chart, the free-fall plane and the sphere, over the whole plane and over cells
// at levels 3 and 30, the source's state at each pixel of an 8² quad is the march's decode of that pixel, bit for bit.
// And a line does not move with the quadtree: the lines of E over the whole plane and over the same plane drawn as the
// four quads of level 1 cross the same grid edges within 1e-9 of the plane.
//
// The depth where f64 no longer tells neighbouring pixels apart is reported, never judged.

fn words(ic: &Ic<f64>) -> Vec<u64> {
    ic.m.iter()
        .chain(ic.r.iter().flatten())
        .chain(ic.p.iter().flatten())
        .map(|x| x.to_bits())
        .collect()
}

/// How a pixel's state is read from the source, at its point of the figure.
type StateAt = dyn Fn(&ChartSource, [f64; 2]) -> Option<Ic<f64>>;

fn check_route(state: &StateAt) {
    for sim in [
        latent_a(),
        Preset::LzEnergy.sim(),
        Preset::FreeFall.sim(),
        Preset::ShapeSphere.sim(),
    ] {
        for (level, x, y) in [(0, 0, 0), (3, 3, 5), (30, 0x1234_5677, 0x2abc_def1)] {
            let quad = Quad {
                address: QuadAddress { level, i: x, j: y },
                n: 8,
            };
            let source = ChartSource::new(&sim, quad.rect()).unwrap();
            let march = Marcher::new(&quad.sim(&sim), [8, 8], false).unwrap();
            for i in 0..64 {
                let at = [((i % 8) as f64 + 0.5) / 8.0, ((i / 8) as f64 + 0.5) / 8.0];
                let want = march.decoded(i as usize).unwrap();
                match state(&source, at) {
                    Some(ic) => assert_eq!(
                        words(&ic),
                        words(&want.ic),
                        "not the picture's decode at level {level}, pixel {i}"
                    ),
                    None => assert!(want.degenerate.is_some(), "a system without a state"),
                }
            }
        }
    }
}

/// Crossings in plane coordinates of the contours of `E` over the rectangle, from its values at the nodes of a grid.
type Crossings = Vec<Pt>;

fn on_decode(sim: &SimConfig, rect: [f64; 4], n: usize) -> Crossings {
    let source = ChartSource::new(sim, rect).unwrap();
    let drawn = lines(
        &source,
        &[set("E", &[-0.12, -0.05])],
        [n, n],
        &mut [None],
        None,
    );
    let plane = |p: &Pt| [0, 1].map(|k| rect[k] + p[k] * (rect[k + 2] - rect[k]));
    drawn[0]
        .lines
        .iter()
        .flat_map(|l| l.points.iter().map(plane))
        .collect()
}

#[cfg(feature = "controls")]
fn widen(ic: &Ic<f32>) -> Ic<f64> {
    Ic {
        m: ic.m.map(f64::from),
        r: ic.r.map(|v| v.map(f64::from)),
        p: ic.p.map(|v| v.map(f64::from)),
    }
}

/// The control's route: the f32 records of a quad's texels, their centres the grid's nodes.
#[cfg(feature = "controls")]
fn on_records(sim: &SimConfig, rect: [f64; 4], n: usize) -> Crossings {
    let mut key = sim.clone();
    let half = [0, 1].map(|k| (rect[k + 2] - rect[k]) / 2.0);
    key.chart.window = Window {
        centre: [rect[0] + half[0], rect[1] + half[1]],
        half,
    };
    let march = Marcher::new(&key, [n, n], false).unwrap();
    let grid = Grid {
        size: [n, n],
        values: (0..n * n)
            .map(|i| Some(energy(&widen(&narrow(&march.decoded(i).unwrap().ic)))))
            .collect(),
    };
    [-0.12, -0.05]
        .iter()
        .flat_map(|&level| render::lines::contour::extract(&grid, level))
        .flat_map(|(points, _)| points)
        .map(|p| [0, 1].map(|k| rect[k] + (p[k] + 0.5) / n as f64 * 2.0 * half[k]))
        .collect()
}

fn check_unmoved(route: &dyn Fn(&SimConfig, [f64; 4], usize) -> Crossings) {
    let sim = Preset::LzEnergy.sim();
    let whole = route(&sim, WHOLE, 17);
    let quads: Crossings = [(0.0, 0.0), (0.5, 0.0), (0.0, 0.5), (0.5, 0.5)]
        .into_iter()
        .flat_map(|(u, v)| route(&sim, [u, v, u + 0.5, v + 0.5], 9))
        .collect();
    assert!(whole.len() > 10, "too few crossings to compare");
    for p in &whole {
        let d = quads
            .iter()
            .map(|q| libm::hypot(p[0] - q[0], p[1] - q[1]))
            .fold(f64::INFINITY, f64::min);
        assert!(d <= 1e-9, "a line moved by {d:e} under refinement");
    }
}

#[test]
fn contour_eval() {
    check_route(&|source, at| source.state(at));
    check_unmoved(&on_decode);
    // Reported: how deep a 960-pixel row still has a different h at every pixel.
    let sim = latent_a();
    let resolves = |level: u32| {
        let side = libm::ldexp(1.0, -(level as i32));
        let u0 = libm::ldexp(libm::floor(libm::ldexp(0.3, level as i32)), -(level as i32));
        let source = ChartSource::new(&sim, [u0, u0, u0 + side, u0 + side]).unwrap();
        let row: Vec<_> = (0..960)
            .map(|i| read(&source, "h", [(i as f64 + 0.5) / 960.0, 0.5]))
            .collect();
        row.windows(2).all(|w| w[0] != w[1])
    };
    let deepest = (0..60).take_while(|&l| resolves(l)).last();
    println!("contour_eval: f64 tells every pixel of a 960-pixel row apart to level {deepest:?}");
}

negative_control!(
    contour_eval,
    "a contour read back from the quads' f32 records",
    expected = "under refinement",
    check_unmoved(&on_records)
);

mod route_control {
    use super::*;

    negative_control!(
        contour_eval,
        "each pixel's corner decoded for its centre",
        expected = "not the picture's decode",
        check_route(&|source, at| source.state(at.map(|x| x - 1.0 / 16.0)))
    );
}

// ── contour_extract ────────────────────────────────────────────────────────────────────────────────────────────────
//
// Pass: on the latent chart, the (L_z, E) chart and the Burrau θ × K chart, contours of h and v at the values of the
// ruler's ticks meet the ruler's edge at the ticks, within 1e-9 of the figure, one crossing a tick; and on the mass chart
// and the (L_z, E) chart shown past their squares no segment's ends or middle are on a pixel the picture draws as no system.

fn ruler(sim: &SimConfig, side: Side) -> EdgeAxis {
    match ChartAxes::of(sim) {
        Some(axes) => axes.edge(side, WHOLE, 6, 1e-13).unwrap(),
        None => edge_axis(&LinearWindow::latent(&sim.plane), side, 6).unwrap(),
    }
}

/// Where the lines cross the figure's edge `side`, along it, with their levels.
fn met(drawn: &SetLines, side: Side) -> Vec<(f64, f64)> {
    let (k, at) = match side {
        Side::Bottom => (0, 0.0),
        Side::Top => (0, 1.0),
        Side::Left => (1, 0.0),
        Side::Right => (1, 1.0),
    };
    drawn
        .lines
        .iter()
        .flat_map(|l| l.points.iter().map(|p| (l.level, *p)))
        .filter(|(_, p)| p[1 - k] == at)
        .map(|(level, p)| (level, p[k]))
        .collect()
}

fn check_on(drawn: &SetLines, axis: &EdgeAxis) {
    let crossings = met(drawn, axis.side);
    let inside: Vec<_> = axis
        .ticks
        .iter()
        .filter(|t| t.x > 1e-6 && t.x < 1.0 - 1e-6)
        .collect();
    assert!(inside.len() >= 2, "too few ticks to check");
    for t in inside {
        let d = crossings
            .iter()
            .filter(|(level, _)| *level == t.value)
            .map(|(_, x)| (x - t.x).abs())
            .fold(f64::INFINITY, f64::min);
        assert!(d <= 1e-9, "the line at {} is {d:e} off its tick", t.value);
    }
}

fn check_ticks(h: &str) {
    for sim in [
        latent_a(),
        Preset::LzEnergy.sim(),
        Preset::BurrauThetaK.sim(),
    ] {
        for (expr, side) in [(h, Side::Bottom), ("v", Side::Left)] {
            let axis = ruler(&sim, side);
            let levels: Vec<f64> = axis.ticks.iter().map(|t| t.value).collect();
            let source = ChartSource::new(&sim, WHOLE).unwrap();
            let drawn = lines(&source, &[set(expr, &levels)], [31, 23], &mut [None], None);
            check_on(&drawn[0], &axis);
        }
    }
}

/// A source with no totality: every pixel's decode read, tagged or not.
#[cfg(feature = "controls")]
struct Untagged(ChartSource);

#[cfg(feature = "controls")]
impl Source for Untagged {
    fn read(&self, at: [f64; 2], wanted: &Wanted, out: &mut [f64; VARIABLES]) -> bool {
        let key = &self.0.key;
        let p = key.chart.window.at(at[0], at[1]);
        read_state(&self.0.held.decode(p, key).unwrap().ic, wanted, out);
        true
    }
}

fn check_blank(source_of: &dyn Fn(ChartSource) -> Box<dyn Source>) {
    for sim in [Preset::RotatingSimplex.sim(), Preset::LzEnergy.sim()] {
        let source = source_of(ChartSource::new(&sim, PAST).unwrap());
        let sets = [
            set("m1", &[0.2, 0.4]),
            set("U", &[-3.0, -2.0, -1.0, -0.5]),
            set("E", &[-0.15, -0.1]),
        ];
        let mut n = 0;
        for drawn in lines(&*source, &sets, [41, 41], &mut [None; 3], None) {
            for w in drawn.lines.iter().flat_map(|l| l.points.windows(2)) {
                let mid = [0, 1].map(|k| (w[0][k] + w[1][k]) / 2.0);
                for at in [w[0], mid, w[1]] {
                    assert!(!is_blank(&sim, past(at)), "a line over a blank pixel");
                }
                n += 1;
            }
        }
        assert!(n > 20, "too few segments to check");
    }
}

#[test]
fn contour_extract() {
    check_ticks("h");
    check_blank(&|s| Box::new(s));
}

negative_control!(
    contour_extract,
    "a contour of h + 0.001",
    expected = "off its tick",
    check_ticks("h + 0.001")
);

mod blank_control {
    use super::*;

    negative_control!(
        contour_extract,
        "a pixel's decode read whatever its tag",
        expected = "a line over a blank pixel",
        check_blank(&|s| Box::new(Untagged(s)))
    );
}

// ── energy_contours ────────────────────────────────────────────────────────────────────────────────────────────────
//
// Pass: on the (L_z, E) chart tilted 30° into the mass logit z_μ1, under the warp and under the linear mapping, the
// picture's decode at every vertex of each contour E = c has energy c to 1e-9 relative, over at least 50 vertices; and
// the tilt matters: across a row U moves by more than 1e-3, and E with it under the warp. Under the linear mapping E is
// the row's own number by construction, the kinetic energy taking up what U moves.

fn check_energy(expr: &str) {
    for mapping in [Mapping::Warped, Mapping::Linear] {
        let mut sim = Preset::LzEnergy.sim();
        sim.chart.mapping = [mapping; 2];
        let tilt = ChartTilt {
            tau1: 30.0,
            tau2: 0.0,
            map: TiltMap::Sheet,
            x: 6,
            y: 7,
            pivot: [0.5, 0.5],
        };
        sim.chart.id = sim.chart.id.with_tilt(Some(tilt)).unwrap();
        let source = ChartSource::new(&sim, WHOLE).unwrap();
        // The energy at the middle of each contour of `t` is the level its other points are held to in the control.
        let ts = [0.3, 0.5, 0.7];
        let centre = ts.map(|t| energy(&picture(&sim, [0.5, t]).0));
        let across = |f: fn(&Ic<f64>) -> f64| {
            (f(&picture(&sim, [0.7, 0.5]).0) - f(&picture(&sim, [0.3, 0.5]).0)).abs()
        };
        assert!(across(potential) > 1e-3, "the tilt does not move U");
        assert_eq!(
            across(energy) > 1e-3,
            mapping == Mapping::Warped,
            "E along a row"
        );
        let levels = if expr == "E" { centre } else { ts };
        let drawn = lines(&source, &[set(expr, &levels)], [41, 41], &mut [None], None);
        let mut worst = 0.0_f64;
        let mut n = 0;
        for l in &drawn[0].lines {
            let c = centre[levels.iter().position(|x| *x == l.level).unwrap()];
            for &p in &l.points {
                worst = worst.max(((energy(&picture(&sim, p).0) - c) / c).abs());
                n += 1;
            }
        }
        println!("energy_contours: {mapping:?}, {n} vertices, worst relative error {worst:e}");
        assert!(n >= 50, "only {n} vertices");
        assert!(worst <= 1e-9, "the line is off E = c by {worst:e} relative");
    }
}

#[test]
fn energy_contours() {
    check_energy("E");
}

negative_control!(
    energy_contours,
    "a contour of the axis fraction t",
    expected = "the line is off E = c",
    check_energy("t")
);

// ── contour_blend_ends ─────────────────────────────────────────────────────────────────────────────────────────────
//
// Pass: on a blend of the latent chart and the (L_z, E) chart, at s = 0 and s = 1 every set (h, z_μ1, E) is drawn once
// at share 1 with the end chart's lines, bit for bit; at s = 0.5, E is drawn once, and h twice at shares 0.5 and 0.5,
// end A's lines on A's ticks and end B's on B's, within 1e-9 of the figure.

type Both = (
    LatentLeaves<Defaults>,
    ChartLeaves<kernel::chart::InvariantLE<f64>, Defaults>,
);

fn le64(sim: &SimConfig) -> kernel::chart::InvariantLE<f64> {
    let ChartId::InvariantLe {
        z_cfg,
        z_mass,
        k_max,
        gamma_k,
        ..
    } = sim.chart.id
    else {
        panic!("not the (L_z, E) chart")
    };
    kernel::chart::InvariantLE(kernel::chart::invariant::Invariant {
        z_cfg,
        z_mass,
        k_max,
        gamma_k,
    })
}

fn blend_at(s: f64) -> (Blend, Both) {
    let sim = Preset::LzEnergy.sim();
    let chart = le64(&sim);
    let b = View::kernel(&chart, sim).unwrap();
    let blend = Blend::new(View::latent(latent_a()), b, BlendPath::BlockLine, s).unwrap();
    (
        blend,
        (LatentLeaves::new(), ChartLeaves::new(chart).unwrap()),
    )
}

type Pass = dyn Fn(&Blend, &Both, &ContourSet) -> Vec<(f64, SetLines)>;

fn own(blend: &Blend, leaves: &Both, set: &ContourSet) -> Vec<(f64, SetLines)> {
    blend_lines(blend, leaves, set, [25, 25], &mut [None, None], None)
}

fn check_ends_exact(pass: &Pass) {
    for (s, sim) in [(0.0, latent_a()), (1.0, Preset::LzEnergy.sim())] {
        let (blend, leaves) = blend_at(s);
        let source = ChartSource::new(&sim, WHOLE).unwrap();
        for expr in ["h", "z_μ1", "E"] {
            let mut set = set(expr, &[]);
            set.levels = Levels::Count(5);
            let drawn = pass(&blend, &leaves, &set);
            let want = lines(&source, &[set], [25, 25], &mut [None], None).remove(0);
            assert_eq!(
                drawn.len(),
                1,
                "{expr} at s = {s} is drawn {} times",
                drawn.len()
            );
            assert_eq!(drawn[0].0, 1.0);
            assert_eq!(drawn[0].1, want, "{expr} at s = {s} is not the end chart's");
        }
    }
}

fn check_middle(expr: &str, pass: &Pass) {
    let (blend, leaves) = blend_at(0.5);
    assert_eq!(pass(&blend, &leaves, &set("E", &[-0.1])).len(), 1);
    let sims = [latent_a(), Preset::LzEnergy.sim()];
    let axes = sims.map(|sim| ruler(&sim, Side::Bottom));
    let levels: Vec<f64> = axes
        .iter()
        .flat_map(|a| a.ticks.iter().map(|t| t.value))
        .collect();
    let drawn = pass(&blend, &leaves, &set(expr, &levels));
    assert_eq!(drawn.len(), 2, "h is drawn once for each end");
    for ((share, drawn), axis) in drawn.iter().zip(&axes) {
        assert_eq!(*share, 0.5);
        check_on(drawn, axis);
    }
}

#[test]
fn contour_blend_ends() {
    check_ends_exact(&own);
    check_middle("h", &own);
}

mod ends_control {
    use super::*;

    /// Both ends drawn whatever their shares.
    #[cfg(feature = "controls")]
    fn both(blend: &Blend, leaves: &Both, set: &ContourSet) -> Vec<(f64, SetLines)> {
        [(End::A, 1.0 - blend.s()), (End::B, blend.s())]
            .map(|(end, share)| {
                let source = BlendSource::at_end(blend, leaves, end);
                let sets = core::slice::from_ref(set);
                let mut drawn = lines(&source, sets, [25, 25], &mut [None], None);
                (share, drawn.remove(0))
            })
            .into()
    }

    negative_control!(
        contour_blend_ends,
        "an end of no share drawn",
        expected = "is drawn 2 times",
        check_ends_exact(&both)
    );
}

negative_control!(
    contour_blend_ends,
    "a contour of h + 0.001 for each end",
    expected = "off its tick",
    check_middle("h + 0.001", &own)
);

/// `h` as the summed axis value `(1 − s)·h_A + s·h_B`, drawn for each end.
#[cfg(feature = "controls")]
fn summed(blend: &Blend, leaves: &Both, set: &ContourSet) -> Vec<(f64, SetLines)> {
    struct Sum<'a>(BlendSource<'a, Both>, BlendSource<'a, Both>, f64);
    impl Source for Sum<'_> {
        fn read(&self, at: [f64; 2], wanted: &Wanted, out: &mut [f64; VARIABLES]) -> bool {
            let mut b = *out;
            let read = self.0.read(at, wanted, out) && self.1.read(at, wanted, &mut b);
            out[0] = (1.0 - self.2) * out[0] + self.2 * b[0];
            read
        }
    }
    if set.expr != "h" {
        return own(blend, leaves, set);
    }
    let sum = Sum(
        BlendSource::at_end(blend, leaves, End::A),
        BlendSource::at_end(blend, leaves, End::B),
        blend.s(),
    );
    let drawn = lines(
        &sum,
        core::slice::from_ref(set),
        [25, 25],
        &mut [None],
        None,
    )
    .remove(0);
    vec![(0.5, drawn.clone()), (0.5, drawn)]
}

mod summed_control {
    use super::*;

    negative_control!(
        contour_blend_ends,
        "h as the summed axis value",
        expected = "off its tick",
        check_middle("h", &summed)
    );
}

// ── contour_steps ──────────────────────────────────────────────────────────────────────────────────────────────────
//
// Pass: the lines are the same, bit for bit, whether the grid is evaluated and solved at once, 47 nodes, no whole
// number of rows, and one unit of solving at a time, or on the pool's workers; and between two looks at whether to go
// on, a solve decodes at most `MOST` points, four edges' worth, with the lines taking at least ten times that in all.
// Controls: a pass that misses a row; the lines solved in one go. And a call decodes the nodes it is asked for, no
// more. Control: a row more.

fn check_steps(skip: bool) {
    let source = ChartSource::new(&Preset::LzEnergy.sim(), WHOLE).unwrap();
    let sets = [set("E", &[-0.1]), set("h", &[0.0, 0.1]), set("θ", &[1.0])];
    let size = [20, 14];
    let mut held = [None; 3];
    let whole = lines(&source, &sets, size, &mut held, None);
    let pooled = lines(
        &source,
        &sets,
        size,
        &mut held,
        Some(crate::pool::shared().unwrap()),
    );
    assert_eq!(whole, pooled, "the workers draw other lines");
    let mut evaluation = Evaluation::new(&sets, size);
    while !evaluation.is_done() {
        evaluation.advance(&source, 47, None);
    }
    if skip {
        for sheet in &mut evaluation.sheets {
            sheet.grid.values.rotate_left(size[0]);
        }
    }
    while !evaluation.solve(&source, &sets, &mut held, None, &|| false) {}
    assert_eq!(
        whole,
        evaluation.into_lines(),
        "the stepped grid draws other lines"
    );
}

/// Four edges solved with every evaluation one can take.
const MOST: usize = 4 * 80;

/// A source that counts the points decoded.
struct Counted(ChartSource, core::sync::atomic::AtomicUsize);

impl Source for Counted {
    fn read(&self, at: [f64; 2], wanted: &Wanted, out: &mut [f64; VARIABLES]) -> bool {
        self.1.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        self.0.read(at, wanted, out)
    }
}

fn check_shares(asked: bool) {
    use core::sync::atomic::{AtomicUsize, Ordering::Relaxed};
    let source = Counted(
        ChartSource::new(&Preset::LzEnergy.sim(), WHOLE).unwrap(),
        AtomicUsize::new(0),
    );
    let mut many = set("E", &[]);
    many.levels = Levels::Count(40);
    let sets = [many, set("r12", &[1.0])];
    let mut evaluation = Evaluation::new(&sets, [160, 40]);
    evaluation.advance(&source, usize::MAX, None);
    let start = source.1.load(Relaxed);
    let (last, most) = (AtomicUsize::new(start), AtomicUsize::new(0));
    let more = || {
        if asked {
            let now = source.1.load(Relaxed);
            most.fetch_max(now - last.swap(now, Relaxed), Relaxed);
        }
        true
    };
    assert!(evaluation.solve(&source, &sets, &mut [None; 2], None, &more));
    more();
    let all = source.1.load(Relaxed) - start;
    most.fetch_max(source.1.load(Relaxed) - last.load(Relaxed), Relaxed);
    assert!(all >= 10 * MOST, "only {all} points in all");
    let most = most.load(Relaxed);
    assert!(most <= MOST, "{most} points between two looks");
}

#[test]
fn contour_steps() {
    check_steps(false);
    check_shares(true);
    check_asked(7);
}

fn check_asked(asked: usize) {
    use core::sync::atomic::{AtomicUsize, Ordering::Relaxed};
    let source = Counted(
        ChartSource::new(&Preset::LzEnergy.sim(), WHOLE).unwrap(),
        AtomicUsize::new(0),
    );
    let mut evaluation = Evaluation::new(&[set("E", &[-0.1])], [160, 40]);
    evaluation.advance(&source, asked, None);
    assert_eq!(source.1.load(Relaxed), 7, "nodes decoded unasked");
}

mod asked_control {
    use super::*;

    negative_control!(
        contour_steps,
        "a row more than asked",
        expected = "nodes decoded unasked",
        check_asked(7 + 160)
    );
}

mod shares_control {
    use super::*;

    negative_control!(
        contour_steps,
        "the lines solved without a look at the time",
        expected = "points between two looks",
        check_shares(false)
    );
}

negative_control!(
    contour_steps,
    "a row out of its place",
    expected = "the stepped grid draws other lines",
    check_steps(true)
);
