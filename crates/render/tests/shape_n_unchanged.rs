//! Shape n̂'s colour node is unchanged by Chart position's colour slot: its Site blend, at each of six settings over
//! 400 seeded shapes, gives the values recorded in `data/shape_n_baseline.txt`, which were written by this test's bless
//! mode on the tree before the colour slot existed.
//!
//! **Criterion, written before the run.** Over 400 shapes × 3 channels, at each setting:
//! - the three OKLab settings: 0 of the 3600 values differ in their bits from the record. They reach no platform maths:
//!   the weights' `exp` and the swatches' hues are the pinned libm's, the rest is `+ − × ÷`;
//! - the three encoded-RGB settings, which go through the platform's `powf` twice: 0 of the 3600 values are further than
//!   [`RGB_BOUND`] from the record;
//! - the shipped Site blend node is registered and makes its code.
//!
//! Controls: the sphere path reached by a flat node's code (the flat lattice's similarity `−|n̂ − p|²` in place of
//! `n̂·p`) fails both arms, each shape's `x` one unit off fails the bitwise arm, the swatches `10⁻¹³` lighter fail the
//! bounded arm, and Shape n̂'s registration removed fails.
//!
//! **The shapes** are built with `engine::exact`'s correctly rounded sine and cosine: a platform's own differ in the last
//! bit from one platform to the next, and so do the values made from them.
//!
//! **The RGB bound**, with `u = 2⁻⁵³`, so that a unit in the last place is at most `u` below 1 and `2u` in `[1, 2)`. Two
//! platforms run the same operations and differ in `powf` alone, taken as within one unit of the exact power on each
//! (glibc's documented bound; an assumption for a library that documents none), so `2u` between them on a result below 1.
//! An operation on operands `δ` apart gives results at most its own amplification of `δ`, and one unit, apart.
//! 1. The encode, `v = 1.055·x^(1/2.4) − 0.055`: `1.055·2u`, a unit for the product and one for the difference:
//!    `2.11u + 2u + 2u = 6.11u`.
//! 2. The mean, `m = Σwv / Σw`: the weights are the same bits on both, the largest is 1 and `v ≤ 1`. The mean passes on
//!    `6.11u`; the products add `2u`, the `n − 1` sums `2u` each and the quotient `2u`. `n ≤ 8` sites have weight (corner8;
//!    Nearest's others are exact zeros): `6.11u + 2u + 14u + 2u = 24.11u`.
//! 3. The decode's base, `t = (m + 0.055)/1.055`: `(24.11u + 2u)/1.055 + 2u = 26.75u`.
//! 4. The decode, `t^2.4`, slope at most 2.4 on `[0, 1]`: `2.4·26.75u + 2u = 66.2u`. Its linear segment's slope is 1/12.92.
//!
//! The clamps move no two values apart. `67u` holds it, where both platforms take the same segment of the decode: the
//! segments do not meet exactly, so the test also holds every recorded value clear of their join.

use render::colour::site_blend::{blend, weights, Kernel, Preset, Space};
use render::colour::sites::{self, Site};
use render::colour::space::{SRGB_DECODE_THRESHOLD, SRGB_SLOPE};
use render::colour::swatch::{self, Swatch};
use validation::{exact, negative_control};

const BASELINE: &str = include_str!("data/shape_n_baseline.txt");
const SHAPES: usize = 400;

/// How far an encoded-RGB setting's value may be from the record: `67·2⁻⁵³`, derived in the module's note.
const RGB_BOUND: f64 = 67.0 * (f64::EPSILON / 2.0);

/// The decode's value where its two segments join, and how near it no recorded value may be.
const JOIN: f64 = SRGB_DECODE_THRESHOLD / SRGB_SLOPE;
const JOIN_CLEARANCE: f64 = 1e-7;

/// What a control breaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(feature = "controls"), allow(dead_code))]
enum Fault {
    None,
    /// The flat lattice's similarity reaching the sphere path.
    FlatOnSphere,
    /// Shape n̂'s Site blend node not registered.
    Unregistered,
    /// Each shape's `x` one unit in the last place off.
    ShapeOneUnitOff,
    /// Each swatch's lightness `10⁻¹³` up.
    LighterSwatches,
}

/// Which settings a check reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Arm {
    /// The OKLab settings, bit for bit.
    Bitwise,
    /// The encoded-RGB settings, within [`RGB_BOUND`].
    Bounded,
}

impl Arm {
    fn of(space: Space) -> Arm {
        match space {
            Space::Oklab => Arm::Bitwise,
            Space::Rgb => Arm::Bounded,
        }
    }
}

/// The six settings: every static site set, each kernel, both blend spaces.
fn settings() -> Vec<(&'static str, Preset)> {
    let (l, c) = swatch::preset_lc();
    let set = |kernel, space, sites: Vec<Site>, colours: Vec<Swatch>| Preset {
        kernel,
        space,
        sites,
        colours,
    };
    vec![
        (
            "axes6 vmf3 oklab",
            set(
                Kernel::Vmf { kappa: 3.0 },
                Space::Oklab,
                sites::axes6(),
                swatch::full_oklab(l, c),
            ),
        ),
        (
            "fib24 top3 oklab",
            set(
                Kernel::TopK { k: 3, ks: 3.0 },
                Space::Oklab,
                sites::fib(24),
                swatch::golden_angle(24, l, c),
            ),
        ),
        (
            "ico12 nearest oklab",
            set(
                Kernel::Nearest,
                Space::Oklab,
                sites::ico12(),
                swatch::golden_angle(12, l, c),
            ),
        ),
        (
            "corner8 vmf6 rgb",
            set(
                Kernel::Vmf { kappa: 6.0 },
                Space::Rgb,
                sites::corner8(),
                swatch::golden_angle(8, l, c),
            ),
        ),
        (
            "axes6 top2 rgb",
            set(
                Kernel::TopK { k: 2, ks: 5.0 },
                Space::Rgb,
                sites::axes6(),
                swatch::okabe_ito(l, c),
            ),
        ),
        (
            "fib32 nearest rgb",
            set(
                Kernel::Nearest,
                Space::Rgb,
                sites::fib(32),
                swatch::golden_angle(32, l, c),
            ),
        ),
    ]
}

/// `n` seeded shapes, uniform on the sphere.
fn shapes(n: usize) -> Vec<[f64; 3]> {
    let mut state = 0x5eed_0f5a_9e00_0001u64;
    let mut next = move || {
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^= z >> 31;
        (z >> 11) as f64 / (1u64 << 53) as f64
    };
    (0..n)
        .map(|_| {
            let z = 2.0 * next() - 1.0;
            let phi = 2.0 * std::f64::consts::PI * next();
            let r = (1.0 - z * z).max(0.0).sqrt();
            let (sin, cos) = exact::sin_cos(phi);
            [r * cos, r * sin, z]
        })
        .collect()
}

/// The colour of `n` at `p` with `fault`.
fn colour(fault: Fault, p: &Preset, n: [f64; 3]) -> [f64; 3] {
    match fault {
        Fault::FlatOnSphere => {
            let d: Vec<f64> = p
                .sites
                .iter()
                .map(|s| -((n[0] - s[0]).powi(2) + (n[1] - s[1]).powi(2) + (n[2] - s[2]).powi(2)))
                .collect();
            let count = p.sites.len().min(p.colours.len());
            render::colour::site_blend::mean(
                p.space,
                &weights(p.kernel, &d[..count]),
                &p.colours[..count],
            )
        }
        Fault::ShapeOneUnitOff => blend(
            p.kernel,
            p.space,
            &p.sites,
            &p.colours,
            [n[0].next_up(), n[1], n[2]],
        ),
        Fault::LighterSwatches => {
            let lighter: Vec<Swatch> = p
                .colours
                .iter()
                .map(|c| [c[0] + 1e-13, c[1], c[2]])
                .collect();
            blend(p.kernel, p.space, &p.sites, &lighter, n)
        }
        Fault::None | Fault::Unregistered => blend(p.kernel, p.space, &p.sites, &p.colours, n),
    }
}

/// Each setting's values, one a shape: its arm, its label (the setting's name and the shape's index) and the colour.
fn record(fault: Fault) -> Vec<(Arm, String, [f64; 3])> {
    let mut out = Vec::new();
    for (name, p) in settings() {
        let node = match fault {
            Fault::Unregistered => "shape_n_site_blend_removed",
            _ => render::registry::SITE_BLEND,
        };
        render::registry::named(render::assemble::Kind::Map, node)
            .unwrap_or_else(|e| panic!("Shape n̂'s Site blend is not registered: {e}"));
        p.node_text().expect("the Site blend node makes its code");
        for (i, n) in shapes(SHAPES).into_iter().enumerate() {
            out.push((
                Arm::of(p.space),
                format!("{name} {i}"),
                colour(fault, &p, n),
            ));
        }
    }
    out
}

/// The baseline's line of `label` and `c`: the three values' bits in hex.
fn line(label: &str, c: [f64; 3]) -> String {
    let [r, g, b] = c.map(f64::to_bits);
    format!("{label} {r:016x} {g:016x} {b:016x}")
}

/// A baseline line's label and values.
fn parse(line: &str) -> (String, [f64; 3]) {
    let mut words: Vec<&str> = line.split(' ').collect();
    let bits = words.split_off(words.len() - 3);
    let value =
        |k: usize| f64::from_bits(u64::from_str_radix(bits[k], 16).expect("a value's bits"));
    (words.join(" "), [value(0), value(1), value(2)])
}

fn check(fault: Fault, arm: Arm) {
    let now = record(fault);
    let was: Vec<(String, [f64; 3])> = BASELINE.lines().map(parse).collect();
    assert_eq!(
        was.len(),
        now.len(),
        "the record holds {} lines, the build {}",
        was.len(),
        now.len()
    );
    let (mut values, mut out, mut worst) = (0, 0, 0f64);
    for ((label, a), (of, name, b)) in was.iter().zip(&now) {
        assert_eq!(label, name, "the record's line");
        if *of != arm {
            continue;
        }
        for (a, b) in a.iter().zip(b) {
            values += 1;
            let apart = (a - b).abs();
            worst = worst.max(apart);
            out += usize::from(match arm {
                Arm::Bitwise => a.to_bits() != b.to_bits(),
                Arm::Bounded => apart > RGB_BOUND || apart.is_nan(),
            });
            assert!(
                arm == Arm::Bitwise || (a - JOIN).abs() > JOIN_CLEARANCE,
                "{label}: the recorded {a:e} is at the join of the decode's segments, where the bound does not hold"
            );
        }
    }
    println!("{arm:?}: {values} values, the largest difference {worst:e}");
    assert_eq!(values, 3 * 3 * SHAPES, "the values of three settings");
    match arm {
        Arm::Bitwise => assert_eq!(
            out, 0,
            "{out} of {values} Shape n̂ OKLab values differ from the record"
        ),
        Arm::Bounded => assert_eq!(
            out, 0,
            "{out} of {values} Shape n̂ RGB values are further than {RGB_BOUND:e} from the record"
        ),
    }
}

#[test]
fn shape_n_unchanged() {
    if std::env::var_os("PRINCIPIA_BLESS_SHAPE_N").is_some() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/data/shape_n_baseline.txt"
        );
        let lines: Vec<String> = record(Fault::None)
            .iter()
            .map(|(_, label, c)| line(label, *c))
            .collect();
        std::fs::write(path, lines.join("\n") + "\n").expect("the baseline is written");
        return;
    }
    check(Fault::None, Arm::Bitwise);
    check(Fault::None, Arm::Bounded);
}

#[cfg_attr(not(feature = "controls"), allow(dead_code))]
/// Each fault must fail its arm's `check` with a panic naming `trips`, the assertion it breaks; then panics `expected`.
fn every_fault_fails(expected: &str, faults: &[(Fault, Arm, &str)]) {
    for &(fault, arm, trips) in faults {
        let message = std::panic::catch_unwind(|| check(fault, arm))
            .err()
            .map(|e| {
                e.downcast_ref::<String>()
                    .cloned()
                    .or_else(|| e.downcast_ref::<&str>().map(|s| (*s).to_owned()))
                    .unwrap_or_default()
            })
            .unwrap_or_else(|| panic!("the control {fault:?} passed the {arm:?} check"));
        assert!(
            message.contains(trips),
            "the control {fault:?} failed for another reason: {message}"
        );
    }
    panic!("{expected}");
}

negative_control!(
    shape_n_unchanged,
    "a flat node's similarity, a shape one unit off, lighter swatches and an unregistered node must each fail its arm",
    expected = "every Shape n̂ control failed",
    {
        const BITS: &str = "OKLab values differ from the record";
        const BOUND: &str = "RGB values are further than";
        const UNREGISTERED: &str = "Shape n̂'s Site blend is not registered";
        every_fault_fails(
            "every Shape n̂ control failed",
            &[
                (Fault::FlatOnSphere, Arm::Bitwise, BITS),
                (Fault::FlatOnSphere, Arm::Bounded, BOUND),
                (Fault::ShapeOneUnitOff, Arm::Bitwise, BITS),
                (Fault::LighterSwatches, Arm::Bounded, BOUND),
                (Fault::Unregistered, Arm::Bitwise, UNREGISTERED),
            ],
        )
    }
);
