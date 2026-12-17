//! A saved State map stain renders bitwise the same with the colour slot at its default: the CPU twin of the source and
//! its colour node, from the target's projection to the linear colour, gives the bits recorded in
//! `data/state_map_default_baseline.txt`, which this test's bless mode wrote on the tree before the colour slot existed.
//!
//! **Criterion, written before the run.** Over a seeded sweep of chart points on the latent plane in both frames, on the
//! sphere's both hemispheres, and every status, 0 of the colours differ in their bits, the colour node given the view's
//! window as the host gives it. Control: the slot's default base taken as other than the one-to-one gradient fails.
//!
//! The criterion first counted every case. After the first run, the simplex's drawn points (on, left, past the edge)
//! were taken out of the count: the baseline drew them with the plane's map, and the slot gives the simplex its own by
//! design (state map SM6's three primaries mixed by the masses). The simplex's other statuses still count. Later, the
//! View frame's left axes under a negative half-width were also taken out: the baseline drew them at `sign(u)`, on the
//! screen's far side from their on-chart neighbours, and they now take the limit `sign(u)·sign(h)`.

use render::chart_position::slot::NodeParams;
use render::chart_position::{
    decode, field, result_colour_with, Frame, Leaving, Placed, Quotient, Sample, Settings, Status,
    Target, Window, EDGE, TARGET_SPHERE, TARGET_VIEW,
};
use validation::negative_control;

const BASELINE: &str = include_str!("data/state_map_default_baseline.txt");
const BACKGROUND: [f32; 3] = [0.01, 0.02, 0.03];
const ENDED: [f32; 3] = [0.6926, 0.2379, 0.0113];

fn seeded(n: usize) -> Vec<f32> {
    let mut state = 0x0d1f_5eed_0000_0042u64;
    (0..n)
        .map(|_| {
            state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = state;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            z ^= z >> 31;
            ((z >> 40) as f32) / ((1u64 << 24) as f32)
        })
        .collect()
}

/// Each case's colour, one line a case: its label and the colour's bits in hex, or `none`; and whether it changes by
/// design (a point the simplex's map draws, or a View-frame left axis under a negative half-width).
fn record(params: &NodeParams) -> Vec<(String, bool)> {
    let mut out = Vec::new();
    let r = seeded(20000);
    let mut at = 0;
    let mut next = || {
        at += 1;
        r[at - 1]
    };
    let mut push = |label: String, f: [f32; 4], window: &Window| {
        let c = result_colour_with(f, params, window, BACKGROUND, ENDED);
        let simplex_map = matches!(
            decode(f[3]),
            Some((
                Status::On | Status::Left | Status::PastEdge,
                Quotient::Simplex
            ))
        );
        let drawn = matches!(
            decode(f[3]),
            Some((Status::On | Status::Left | Status::PastEdge, _))
        );
        let view_flip =
            drawn && f[2] == 1.0 && (0..2).any(|k| f[k].abs() >= EDGE && window.half[k] < 0.0);
        let by_design = simplex_map || view_flip;
        let line = match c {
            Some(c) => format!(
                "{label} {:08x} {:08x} {:08x}",
                c[0].to_bits(),
                c[1].to_bits(),
                c[2].to_bits()
            ),
            None => format!("{label} none"),
        };
        out.push((line, by_design));
    };
    let base = Settings::default();
    for (view, name) in [(Target::Latent, "latent"), (Target::MassSimplex, "simplex")] {
        for frame in [Frame::Chart, Frame::View] {
            let s = Settings {
                target: TARGET_VIEW,
                view: view.code(),
                frame,
                window: Window {
                    centre: [0.4, 0.55],
                    half: [0.3, -0.25],
                },
                ..base
            };
            for state in [1u32, 0, 2, 3, 4, 5] {
                for i in 0..60 {
                    let u = [4.0 * next() - 1.5, 4.0 * next() - 1.5];
                    let side = |x: f32| {
                        if x < 0.33 {
                            -1.0
                        } else if x > 0.66 {
                            1.0
                        } else {
                            0.0
                        }
                    };
                    let leaves = i % 5 == 0;
                    let placed = Placed {
                        point: u,
                        leaves,
                        sides: if leaves {
                            [side(next()), side(next())]
                        } else {
                            [0.0; 2]
                        },
                    };
                    for leaving in [Leaving::Clamp, Leaving::None] {
                        for after_end in [false, true] {
                            let s = Settings {
                                leaving,
                                after_end,
                                ..s
                            };
                            let smp = Sample {
                                state,
                                forbidden: i == 7,
                                n: [0.0; 3],
                            };
                            push(
                                format!("{name} {frame:?} {state} {i} {leaving:?} {after_end}"),
                                field(&s, &smp, &placed),
                                &s.window,
                            );
                        }
                    }
                }
            }
        }
    }
    let sphere = Settings {
        target: TARGET_SPHERE,
        ..base
    };
    for i in 0..400 {
        let z = 2.0 * next() - 1.0;
        let phi = std::f32::consts::TAU * next();
        let rr = (1.0 - z * z).max(0.0).sqrt();
        let smp = Sample {
            state: 1,
            forbidden: false,
            n: [rr * phi.cos(), rr * phi.sin(), z],
        };
        let none = Placed {
            point: [0.0; 2],
            leaves: false,
            sides: [0.0; 2],
        };
        push(
            format!("sphere {i}"),
            field(&sphere, &smp, &none),
            &sphere.window,
        );
    }
    out
}

fn check(params: &NodeParams) {
    let now = record(params);
    if std::env::var_os("PRINCIPIA_BLESS_STATE_MAP").is_some() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/data/state_map_default_baseline.txt"
        );
        let lines: Vec<&str> = now.iter().map(|(l, _)| l.as_str()).collect();
        std::fs::write(path, lines.join("\n") + "\n").expect("the baseline is written");
        return;
    }
    let was: Vec<&str> = BASELINE.lines().collect();
    assert_eq!(
        was.len(),
        now.len(),
        "the record holds {} cases, the build {}",
        was.len(),
        now.len()
    );
    let differ: Vec<(&&str, &String)> = was
        .iter()
        .zip(&now)
        .filter(|(a, (b, by_design))| !by_design && **a != b.as_str())
        .map(|(a, (b, _))| (a, b))
        .collect();
    let counted = now.iter().filter(|(_, m)| !m).count();
    println!("{counted} of {} cases counted bitwise", now.len());
    assert!(
        differ.is_empty(),
        "{} of {} State map colours differ from the record, the first {:?}",
        differ.len(),
        now.len(),
        &differ[..differ.len().min(3)]
    );
}

#[test]
fn state_map_default_bitwise() {
    check(&NodeParams::default());
}

negative_control!(
    state_map_default_bitwise,
    "the default taken as other than the record's must fail",
    expected = "State map colours differ",
    check(&NodeParams {
        gradient: 2,
        ..NodeParams::default()
    })
);
