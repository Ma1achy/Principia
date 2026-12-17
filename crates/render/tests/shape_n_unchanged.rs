//! Shape n̂'s colour node is unchanged by Chart position's colour slot: its Site blend, at each of six settings over
//! 400 seeded shapes, gives bitwise the values recorded in `data/shape_n_baseline.txt`, which were written by this
//! test's bless mode on the tree before the colour slot existed.
//!
//! **Criterion, written before the run.** 0 of the 7200 values (400 shapes × 6 settings × 3 channels) differ in their
//! bits from the record, and the shipped Site blend node is registered and makes its code at every setting.
//! Controls: the sphere path reached by a flat node's code (the flat lattice's similarity `−|n̂ − p|²` in place of
//! `n̂·p`), and Shape n̂'s registration removed, each fail.

use render::colour::site_blend::{blend, weights, Kernel, Preset, Space};
use render::colour::sites::{self, Site};
use render::colour::swatch::{self, Swatch};
use validation::negative_control;

const BASELINE: &str = include_str!("data/shape_n_baseline.txt");
const SHAPES: usize = 400;

/// What a control breaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(feature = "controls"), allow(dead_code))]
enum Fault {
    None,
    /// The flat lattice's similarity reaching the sphere path.
    FlatOnSphere,
    /// Shape n̂'s Site blend node not registered.
    Unregistered,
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
pub fn shapes(n: usize) -> Vec<[f64; 3]> {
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
            [r * phi.cos(), r * phi.sin(), z]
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
        _ => blend(p.kernel, p.space, &p.sites, &p.colours, n),
    }
}

/// Each setting's values, one line a shape: its name, the shape's index and the colour's three bits in hex.
fn record(fault: Fault) -> Vec<String> {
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
            let c = colour(fault, &p, n);
            out.push(format!(
                "{name} {i} {:016x} {:016x} {:016x}",
                c[0].to_bits(),
                c[1].to_bits(),
                c[2].to_bits()
            ));
        }
    }
    out
}

fn check(fault: Fault) {
    let now = record(fault);
    if fault == Fault::None && std::env::var_os("PRINCIPIA_BLESS_SHAPE_N").is_some() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/data/shape_n_baseline.txt"
        );
        std::fs::write(path, now.join("\n") + "\n").expect("the baseline is written");
        return;
    }
    let was: Vec<&str> = BASELINE.lines().collect();
    assert_eq!(
        was.len(),
        now.len(),
        "the record holds {} lines, the build {}",
        was.len(),
        now.len()
    );
    let mut differ = 0;
    for (a, b) in was.iter().zip(&now) {
        let (wa, wb): (Vec<&str>, Vec<&str>) = (a.split(' ').collect(), b.split(' ').collect());
        differ += wa
            .iter()
            .rev()
            .take(3)
            .zip(wb.iter().rev().take(3))
            .filter(|(x, y)| x != y)
            .count();
    }
    assert_eq!(
        differ,
        0,
        "{differ} of {} Shape n̂ values differ from the record",
        3 * now.len()
    );
}

#[test]
fn shape_n_unchanged() {
    check(Fault::None);
}

#[cfg_attr(not(feature = "controls"), allow(dead_code))]
/// Each fault must fail `check` with a panic naming `trips`, the assertion it breaks; then panics `expected`.
fn every_fault_fails(expected: &str, faults: &[(Fault, &str)]) {
    for &(fault, trips) in faults {
        let message = std::panic::catch_unwind(|| check(fault))
            .err()
            .map(|e| {
                e.downcast_ref::<String>()
                    .cloned()
                    .or_else(|| e.downcast_ref::<&str>().map(|s| (*s).to_owned()))
                    .unwrap_or_default()
            })
            .unwrap_or_else(|| panic!("the control {fault:?} passed the check"));
        assert!(
            message.contains(trips),
            "the control {fault:?} failed for another reason: {message}"
        );
    }
    panic!("{expected}");
}

negative_control!(
    shape_n_unchanged,
    "a flat node's similarity reaching the sphere path, and Shape n̂'s Site blend unregistered, must each fail",
    expected = "every Shape n̂ control failed",
    every_fault_fails("every Shape n̂ control failed", &[(Fault::FlatOnSphere, "Shape n̂ values differ from the record"), (Fault::Unregistered, "Shape n̂'s Site blend is not registered")])
);
