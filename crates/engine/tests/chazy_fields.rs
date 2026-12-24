//! The Chazy fields read from stored records (`engine::field::chazy`), what a stain's lane and the legend are given.
//!
//! Pass criteria, written before the run:
//! - `chazy_r0_from_descriptor`: `√(rho_mag² + lambda_mag²)` is the decoded start's hyperradius, `kernel::chazy`'s,
//!   within 1e-6 relative (some eight f32 ulps, over a dozen rounded operations) on every sample of a slice whose
//!   masses are unequal.
//! - `chazy_lane_is_the_kernels`: over a real march's records, the lane's elements are `chazy_final`, `chazy_status`,
//!   `chazy_structure` and `chazy_q` of each record bit for bit, whether read record by record or from the bytes the
//!   GPU is given; at least three classes occur, so the check is no one-class agreement.
//! - `chazy_legend_counts_the_classes`: each energy stain's hue key gives every class its weighted share of the samples
//!   drawn, to 1e-9, and the shares sum to 100; records of outcomes alone give no class a share but the collision, the
//!   rest being "not measured".
//! - `chazy_quad_to_come_has_no_class`: exactly the samples of a quad still to come are not measured, in the lane and
//!   in the legends' shares.
//! - `chazy_legend_energy_bar`: the second key is a bar over `[0, 1]` that starts, middles and ends on the greys of
//!   OKLab L 0.3, 0.6 and 0.9, to an 8-bit step.

use std::collections::BTreeMap;

use engine::contract::legend::drawn::{legend, Frame, NOT_MEASURED};
use engine::contract::legend::{Legend, LegendKey};
use engine::contract::sim_config::{Horizon, Window};
use engine::contract::stain::preset::graph;
use engine::field::{chazy, Cpu, FieldBackend, RecordBytes, Stored};
use engine::field_service::Body;
use engine::first_slice::{today, Quad};
use engine::quadtree::grid::{assemble_from, Grid};
use kernel::chart::Latent;
use kernel::chazy::{chazy_final, chazy_q, chazy_status, chazy_structure, hyperradius};
use kernel::payload::{sd_I_max, sd_state, ICDescriptor};
use render::chazy_lane::{self, Chazy};
use render::colour::chazy::{FINAL, STRUCTURE_SHOWN};
use render::presets::file::Section;
use validation::negative_control;

fn quad(z0: [f32; 8], size: [usize; 2]) -> Quad<Latent<f32>> {
    let e = |k: usize| core::array::from_fn(|i| if i == k { 1.0f32 } else { 0.0 });
    Quad {
        chart: Latent {
            z0,
            q1: e(0),
            q2: e(1),
        },
        window: Window::SQUARE,
        size,
    }
}

fn check_r0(r_0: fn(&ICDescriptor) -> f32) {
    // Off every axis, so the two masses' coordinates are unequal and both Jacobi arms are long.
    let q = quad([0.0, 0.0, 0.3, -0.4, 0.5, 0.2, -0.6, 0.7], [8, 8]);
    let mut worst = 0.0f32;
    let mut spread = 0.0f32;
    for d in today(&q) {
        let m = d.ic.m;
        spread = spread.max((m[0] - m[1]).abs()).max((m[1] - m[2]).abs());
        let want = hyperradius(&m, &d.ic.r);
        worst = worst.max(((r_0(&d.descriptor) - want) / want).abs());
    }
    println!("R_0 is {worst:.2e} relative from the start's (≤ 1e-6); masses {spread:.3} apart");
    assert!(spread > 0.05, "the slice's masses are nearly equal");
    assert!(
        worst <= 1e-6,
        "R_0 is {worst:e} from the start's hyperradius"
    );
}

#[test]
fn chazy_r0_from_descriptor() {
    check_r0(chazy::r_0);
}

negative_control!(
    chazy_r0_from_descriptor,
    "the inner arm alone is not the hyperradius",
    expected = "from the start's hyperradius",
    check_r0(|ic| ic.rho_mag)
);

fn stored() -> Stored {
    let q = quad([0.0; 8], [12, 12]);
    let sim = engine::contract::sim_config::SimConfig {
        horizon: Horizon::at(20.0),
        ..q.sim_key()
    };
    Cpu.stored(&sim, q.size).expect("the records")
}

fn check_lane(lane: fn(&RecordBytes) -> Vec<u8>) {
    let s = stored();
    let want: Vec<Chazy> = s
        .records
        .iter()
        .map(|r| {
            let m = [r.ic.m0, r.ic.m1, r.ic.m2];
            let (at, p, e, r_0, code) = (
                r.sim.r,
                r.sim.p,
                r.sim.E_0,
                chazy::r_0(&r.ic),
                sd_I_max(r.sim.packed_a),
            );
            let state = sd_state(r.sim.packed_a);
            Chazy {
                final_motion: chazy_final(state, m, at, p, e, r_0, code),
                status: chazy_status(state, m, at, p, e, r_0, code),
                structure: chazy_structure(m, at, p, e, r_0, code),
                q: chazy_q(m, at, p, e, r_0, code),
            }
        })
        .collect();
    let mut classes: Vec<u32> = want.iter().map(|c| c.final_motion).collect();
    classes.sort_unstable();
    classes.dedup();
    println!("classes met: {classes:?}");
    assert!(classes.len() >= 3, "too few classes to tell readings apart");
    let words = |c: Chazy| c.words();
    for (r, w) in s.records.iter().zip(&want) {
        assert_eq!(words(chazy::read(r)), words(*w), "a record read alone");
    }
    // Many copies of the field, uneven in length, so the lane is made in several parts.
    let copies = 41;
    let mut b = s.bytes();
    b.simstate = b.simstate.repeat(copies);
    b.ic = b.ic.repeat(copies);
    let want = chazy_lane::bytes(want.into_iter().map(Some)).repeat(copies);
    assert!(lane(&b) == want, "the lane is not the kernel's fields");
}

#[test]
fn chazy_lane_is_the_kernels() {
    check_lane(chazy::lane);
}

negative_control!(
    chazy_lane_is_the_kernels,
    "a lane read of records whose starts are gone differs",
    expected = "the lane is not the kernel's fields",
    check_lane(|b| chazy::lane(&RecordBytes {
        ic: b.ic.iter().map(|_| 0).collect(),
        ..b.clone()
    }))
);

const STAINS: [&str; 2] = ["chazy_final_energy", "chazy_structure_energy"];

fn legend_of(name: &str, s: &Stored, records: bool, weights: &[u64], bar: usize) -> Legend {
    let g = graph(Section::Production, name).expect("the preset");
    legend(
        &Frame {
            graph: &g,
            field: &s.field,
            records: records.then_some(s),
            ranges: &BTreeMap::new(),
            horizon_steps: 0,
            bar_samples: bar,
        },
        weights,
    )
}

/// The hue key's entries of `name`'s legend, as label and share.
fn hues(l: &Legend) -> Vec<(String, f64)> {
    let LegendKey::Categorical { entries, .. } = &l.keys[0] else {
        panic!("no hue key: {l:?}");
    };
    entries.iter().map(|e| (e.label.clone(), e.share)).collect()
}

/// The legend's shares with samples weighted by `drawn` held to the counts weighted by `counted`.
fn check_shares(s: &Stored, drawn: &[u64], counted: &[u64]) {
    for (name, field) in STAINS.into_iter().zip([FINAL, STRUCTURE_SHOWN]) {
        let mut want = vec![0u64; field.classes.len()];
        for (r, w) in s.records.iter().zip(counted) {
            let c = chazy::read(r);
            let k = match sd_state(r.sim.packed_a) {
                kernel::payload::STATE_COLLISION => want.len() - 1,
                kernel::payload::STATE_DECODE_FAILED | kernel::payload::STATE_SIM_FAILED => {
                    panic!("the slice has a failure")
                }
                _ if name == STAINS[0] => c.final_motion as usize,
                _ => c.structure as usize,
            };
            want[k] += w;
        }
        let total: u64 = want.iter().sum();
        let got = hues(&legend_of(name, s, true, drawn, 16));
        assert_eq!(got.len(), want.len(), "{name}'s entries");
        for ((label, share), n) in got.iter().zip(&want) {
            let want = 100.0 * *n as f64 / total as f64;
            assert!(
                (share - want).abs() < 1e-9,
                "{name}: `{label}` has {share} %, not its samples' {want}"
            );
        }
        let sum: f64 = got.iter().map(|e| e.1).sum();
        assert!(
            (sum - 100.0).abs() < 1e-9,
            "{name}: the shares sum to {sum}"
        );
    }
}

#[test]
fn chazy_legend_counts_the_classes() {
    let s = stored();
    let weights: Vec<u64> = (1..=s.records.len() as u64).map(|i| i * i).collect();
    check_shares(&s, &weights, &weights);
    for name in STAINS {
        let ones = vec![1; s.records.len()];
        let got = hues(&legend_of(name, &s, false, &ones, 16));
        let share = |label: &str| got.iter().find(|e| e.0 == label).expect("the entry").1;
        assert!(share(NOT_MEASURED) > 0.0, "{name}: {got:?}");
        let sum = share(NOT_MEASURED) + share("collision");
        assert!((sum - 100.0).abs() < 1e-9, "{name}, unmeasured: {got:?}");
    }
}

negative_control!(
    chazy_legend_counts_the_classes,
    "samples counted in the reverse order give other shares",
    expected = "not its samples'",
    {
        let s = stored();
        let weights: Vec<u64> = (1..=s.records.len() as u64).map(|i| i * i).collect();
        let reversed: Vec<u64> = weights.iter().rev().copied().collect();
        check_shares(&s, &weights, &reversed)
    }
);

fn check_bar(want: [f64; 3]) {
    let s = stored();
    for name in STAINS {
        let l = legend_of(name, &s, true, &vec![1; s.records.len()], 3);
        let Some(LegendKey::Ramp {
            lo, hi, samples, ..
        }) = l.keys.get(1)
        else {
            panic!("{name} has no bar: {l:?}");
        };
        assert_eq!((*lo, *hi, l.keys.len()), (0.0, 1.0, 2), "{name}");
        for (got, l) in samples.iter().zip(want) {
            // A grey's linear value is the cube of its OKLab L.
            let grey = render::colour::outcome::encode8(l * l * l);
            assert!(
                got.iter().all(|c| c.abs_diff(grey) <= 1),
                "{name}: the bar draws {got:?} at L = {l}, not {grey}"
            );
        }
    }
}

#[test]
fn chazy_legend_energy_bar() {
    check_bar([0.3, 0.6, 0.9]);
}

negative_control!(
    chazy_legend_energy_bar,
    "the bar held to the whole range of lightness differs",
    expected = "the bar draws",
    check_bar([0.0, 0.5, 1.0])
);

fn stored_at(t: f64, size: [usize; 2]) -> Stored {
    let sim = engine::contract::sim_config::SimConfig {
        horizon: Horizon::at(t),
        ..quad([0.0; 8], size).sim_key()
    };
    Cpu.stored(&sim, size).expect("the records")
}

/// A picture of two quads, the first still to come if `missing`: its samples have no class, in the lane or a legend.
fn check_to_come(missing: bool) {
    let n = 8;
    let grid = Grid {
        level: 0,
        first: [0, 0],
        across: [2, 1],
    };
    let body = Body::Stored(stored_at(12.0, [n; 2]));
    let part = Some((&body, [0.0, 0.0, 1.0, 1.0]));
    let first = if missing { None } else { part };
    let Some(Body::Stored(picture)) = assemble_from(&grid, n, &[first, part]) else {
        panic!("not a picture of records");
    };
    let known: Vec<bool> = chazy::lane(&picture.bytes())
        .chunks_exact(chazy_lane::STRIDE)
        .map(|e| {
            let word = |k: usize| u32::from_le_bytes(core::array::from_fn(|i| e[4 * k + i]));
            Chazy::of_words([word(0), word(1)]).is_some()
        })
        .collect();
    let want: Vec<bool> = (0..2 * n * n).map(|i| i % (2 * n) >= n).collect();
    assert!(known == want, "the quad to come is classed");
    for name in STAINS {
        let got = hues(&legend_of(name, &picture, true, &vec![1; 2 * n * n], 2));
        let share = got.iter().find(|e| e.0 == NOT_MEASURED).map(|e| e.1);
        assert!(share.is_some_and(|s| (s - 50.0).abs() < 1e-9), "{got:?}");
    }
}

#[test]
fn chazy_quad_to_come_has_no_class() {
    check_to_come(true);
}

negative_control!(
    chazy_quad_to_come_has_no_class,
    "a picture of two quads held has a class everywhere",
    expected = "the quad to come is classed",
    check_to_come(false)
);
