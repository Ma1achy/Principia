//! The Chazy time stains (drill-down §10.8): the presets `chazy_when_decided` and `chazy_just_changed` over the classes of
//! `validation::chazy_scene`, each sample's two facts of time given in the lane.
//!
//! Pass criteria, written before the run, on the 8-bit picture. The dimming and the two times are the register's.
//! - `chazy_when_decided`: a sample decided at t draws its class's colour at the OKLab lightness `0.3 + 0.6·b(t)`, `b`
//!   1 by `t = 10`, 0 from 800, even in log t between, to within one code a channel; an earlier time is never darker;
//!   one never decided draws the grey `#808080`; one whose time was not measured the "not yet" stipple; a collision and
//!   a failure draw what the flat class stain does.
//! - `chazy_decided_crossed_ends`: with the palest time set after the darkest, one between them draws as its twin says;
//! - `chazy_what_changed`: exactly the samples whose class changed are white; the rest are the flat stain's colour
//!   dimmed in linear light by the register's factor, to within one code; with no previous playhead every sample is the
//!   stipple; a failed decode is the canvas background throughout.
//! - `chazy_time_calibrations`: the times and the dimming the presets draw with are the register's, exactly.

use ledger::constants::{CHAZY_DECIDED_DARK, CHAZY_DECIDED_PALE, CHAZY_UNCHANGED_DIM};
use render::assemble::Tier;
use render::chazy_lane::{self, Chazy, Decided};
use render::colour::chazy::decided_lightness;
use render::colour::combine::{replace_l, LRange};
use render::colour::outcome::encode8;
use render::pipeline_cache::{FrameInputs, NodeKey};
use render::present;
use render::stain_view::{Records, StainView};
use validation::chazy_scene;
use validation::gpu::GpuHarness;
use validation::negative_control;
use validation::stain::{NodeId, NodeKind, Occupant, StainGraph};

fn preset(name: &str) -> StainGraph {
    chazy_scene::graph(name).unwrap_or_else(|e| panic!("{e}"))
}

/// The seven classes' flat stain.
fn flat() -> StainGraph {
    let mut g = StainGraph::new();
    let mut add = |kind, name: &str| {
        g.add(kind, Occupant::Named(name.to_owned()))
            .unwrap_or_else(|e| panic!("{e}"))
    };
    let a = add(NodeKind::Source, "chazy_final");
    let b = add(NodeKind::Map, "chazy_final_motion");
    g.connect(a, b, 0).unwrap_or_else(|e| panic!("{e}"));
    g.connect(b, NodeId(0), 0).unwrap_or_else(|e| panic!("{e}"));
    g
}

/// The scene's samples as `g` draws them, by cell name, `facts` giving sample `i` its two facts.
fn drawn(
    g: &StainGraph,
    facts: impl Fn(usize) -> (Decided, Option<bool>),
) -> Vec<(&'static str, [u8; 3])> {
    let h = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
    let mut s = chazy_scene::scene(chazy_scene::NAMES[0]).unwrap_or_else(|e| panic!("{e}"));
    let n = s.cells.len();
    let lane = chazy_lane::bytes((0..n).map(|i| {
        let (decided, changed) = facts(i);
        Some(Chazy {
            decided,
            changed,
            ..s.fields(i)
        })
    }));
    let bytes = s.set.bytes();
    let mut v = StainView::new(
        h.device(),
        h.queue(),
        wgpu::TextureFormat::Rgba8UnormSrgb,
        [n as u32, 1],
        Records {
            simstate: &bytes.simstate,
            word: &bytes.word,
            ic: &bytes.ic,
            steps: None,
        },
        Tier::FULL,
        FrameInputs {
            ensemble: 0,
            ensemble_spread: 0.0,
            masses: [1.0 / 3.0; 3],
            dt_macro: 0.01,
            delta_0: 1e-6,
            n_renorm: 16,
            horizon_steps: 1000,
            delta_sync: 0.125,
        },
    )
    .unwrap_or_else(|e| panic!("{e}"));
    v.set_chazy(&lane).unwrap_or_else(|e| panic!("{e}"));
    let canonical = g.canonical().unwrap_or_else(|e| panic!("{e}"));
    let keys: Vec<NodeKey> = (0..canonical.stain().nodes().len() as u64).collect();
    v.set_stain(canonical.stain(), &keys)
        .unwrap_or_else(|e| panic!("{e}"));
    v.wait();
    assert!(v.errors().is_empty(), "{:?}", v.errors());
    for (key, node) in keys.iter().zip(&canonical.nodes) {
        for (p, value) in &node.params {
            v.set_param(*key, p, value)
                .unwrap_or_else(|e| panic!("{e}"));
        }
    }
    let image = v.render(n as u32, 1).unwrap_or_else(|e| panic!("{e}"));
    let at = |i: usize| core::array::from_fn(|k| image.bytes[4 * i + k]);
    s.cells
        .iter()
        .enumerate()
        .map(|(i, c)| (c.name, at(i)))
        .collect()
}

/// Whether a cell's sample has no motion to time: a collision or a failure.
fn ended(name: &str) -> bool {
    ["collision", "sim_failed", "decode_failed"].contains(&name)
}

fn stipple(c: [u8; 3]) -> bool {
    [present::not_yet(), present::not_yet_dot()]
        .iter()
        .any(|s| s.map(encode8) == c)
}

fn near(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 1)
}

/// `given` turns the time asked for into the one in the lane.
fn check_decided(given: fn(f32) -> f32) {
    let g = preset("chazy_when_decided");
    let own = drawn(&flat(), |_| (Decided::NotMeasured, None));
    let range = LRange {
        l_min: 0.3,
        l_max: 0.9,
    };
    let mut before = vec![[255u8; 3]; own.len()];
    for t in [0.0f32, 10.0, 40.0, 90.0, 300.0, 800.0, 5000.0] {
        let b = f64::from(decided_lightness(t, 10.0, 800.0));
        let got = drawn(&g, |_| (Decided::At(given(t)), None));
        for (i, ((name, c), (_, class))) in got.iter().zip(&own).enumerate() {
            if ended(name) {
                assert_eq!(c, class, "{name}: not its class stain's");
                continue;
            }
            let want = replace_l(range, present::srgb8(*class), b).map(encode8);
            assert!(
                near(*c, want),
                "{name}, decided at {t}: {c:02X?}, not {want:02X?}"
            );
            assert!(
                c.iter().zip(before[i]).all(|(a, b)| *a <= b),
                "{name}: later is lighter at {t}"
            );
            before[i] = *c;
        }
    }
    let never = drawn(&g, |_| (Decided::Never, None));
    let unmeasured = drawn(&g, |_| (Decided::NotMeasured, None));
    for (((name, a), (_, b)), (_, class)) in never.iter().zip(&unmeasured).zip(&own) {
        if ended(name) {
            assert_eq!([a, b], [class, class], "{name}: not its class stain's");
        } else {
            assert_eq!(*a, [0x80; 3], "{name}: never decided");
            assert!(stipple(*b), "{name}: unmeasured, it draws {b:02X?}");
        }
    }
}

#[test]
fn chazy_when_decided() {
    check_decided(|t| t);
}

/// The lightness's ends crossed: a time between them is past the darkest, in the picture as in the twin.
fn check_crossed(twin: fn(f32, f32, f32) -> f32) {
    let mut g = preset("chazy_when_decided");
    let id = g
        .nodes()
        .find(|n| n.occupant == Occupant::Named("chazy_decided_lightness".into()))
        .expect("the lightness")
        .id;
    for (name, t) in [("t_pale", 800.0), ("t_dark", 10.0)] {
        g.set_param(id, name, vec![t]).expect("the param");
    }
    let range = LRange {
        l_min: 0.3,
        l_max: 0.9,
    };
    let own = drawn(&flat(), |_| (Decided::NotMeasured, None));
    let got = drawn(&g, |_| (Decided::At(40.0), None));
    let b = f64::from(twin(40.0, 800.0, 10.0));
    for ((name, c), (_, class)) in got.iter().zip(&own).filter(|(g, _)| !ended(g.0)) {
        let want = replace_l(range, present::srgb8(*class), b).map(encode8);
        assert!(near(*c, want), "{name}: {c:02X?}, not {want:02X?}");
    }
}

#[test]
fn chazy_decided_crossed_ends() {
    check_crossed(decided_lightness);
}

negative_control!(
    chazy_decided_crossed_ends,
    "a twin that tests the palest first",
    expected = ", not [",
    check_crossed(|t, pale, dark| if t <= pale {
        1.0
    } else {
        decided_lightness(t, pale, dark)
    })
);

negative_control!(
    chazy_when_decided,
    "a time twice as late is another lightness",
    expected = "decided at",
    check_decided(|t| 2.0 * t)
);

/// `told` turns whether sample `i` changed into what the lane says.
fn check_changed(told: fn(bool) -> bool) {
    let g = preset("chazy_just_changed");
    let own = drawn(&flat(), |_| (Decided::NotMeasured, None));
    let changed = |i: usize| i % 3 == 1;
    let got = drawn(&g, |i| (Decided::NotMeasured, Some(told(changed(i)))));
    let first = drawn(&g, |_| (Decided::NotMeasured, None));
    let dim = CHAZY_UNCHANGED_DIM.number();
    for (i, ((name, c), (_, class))) in got.iter().zip(&own).enumerate() {
        if *name == "decode_failed" {
            assert_eq!([*c, first[i].1], [present::CANVAS_BACKGROUND_SRGB8; 2]);
            continue;
        }
        if changed(i) {
            assert_eq!(*c, [255; 3], "{name}: changed, not white");
        } else {
            let want = present::srgb8(*class).map(|x| encode8(x * dim));
            assert!(
                near(*c, want),
                "{name}: {c:02X?}, not dimmed to {want:02X?}"
            );
        }
        assert!(stipple(first[i].1), "{name}: compared with no playhead");
    }
}

#[test]
fn chazy_what_changed() {
    check_changed(|c| c);
}

negative_control!(
    chazy_what_changed,
    "a comparison told backwards whitens the samples that stayed",
    expected = "not dimmed to",
    check_changed(|c| !c)
);

fn check_calibrations(want: [f64; 3]) {
    let held = |g: &StainGraph, node: &str, param: &str| -> f64 {
        let n = g
            .nodes()
            .find(|n| matches!(&n.occupant, Occupant::Named(o) if o == node))
            .unwrap_or_else(|| panic!("no node {node}"));
        n.params.get(param).cloned().unwrap_or_else(|| {
            let all = g.uniforms(n.id).unwrap_or_else(|e| panic!("{e}"));
            all.into_iter()
                .find(|u| u.name == param)
                .unwrap_or_else(|| panic!("no {param}"))
                .default
        })[0]
    };
    let (d, c) = (preset("chazy_when_decided"), preset("chazy_just_changed"));
    let got = [
        held(&d, "chazy_decided_lightness", "t_pale"),
        held(&d, "chazy_decided_lightness", "t_dark"),
        held(&c, "number", "value"),
    ];
    assert_eq!(got, want, "the presets are not the register's");
}

#[test]
fn chazy_time_calibrations() {
    check_calibrations([
        CHAZY_DECIDED_PALE.number(),
        CHAZY_DECIDED_DARK.number(),
        CHAZY_UNCHANGED_DIM.number(),
    ]);
}

negative_control!(
    chazy_time_calibrations,
    "another darkest time is not the presets'",
    expected = "not the register's",
    check_calibrations([
        CHAZY_DECIDED_PALE.number(),
        CHAZY_DECIDED_DARK.number() / 2.0,
        CHAZY_UNCHANGED_DIM.number(),
    ])
);
