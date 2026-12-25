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
//! - `chazy_lane_says_what_changed`: with the same samples at an earlier playhead, the lane marks exactly the samples
//!   whose coarse class, `chazy_class`'s with the parabolic labels joined to their hyperbolic ones and the collision
//!   apart, is another; some do and some do not. Samples that started elsewhere are compared with nothing.
//! - `chazy_decided_by_shorter_runs`: a run's times of decision are those of its class at shorter horizons: at the time
//!   given the coarse class is the final one and committed, one landing before it is another; a sample never decided
//!   ends in a working state. Its records are the plain run's, bit for bit.
//! - `chazy_decided_dates_no_collision`: a collided sample has no time, whatever class it held.
//! - `chazy_quad_to_come_has_no_class`: exactly the samples of a quad still to come are not measured, in the lane and
//!   in the legends' shares.
//! - `chazy_time_legends`: the time stains' legends are their classes', then the times' bar from log₁₀ 10 to log₁₀ 800,
//!   light to dark, with the undecided, or the mark.
//! - `chazy_legend_energy_bar`: the second key is a bar over `[0, 1]` that starts, middles and ends on the greys of
//!   OKLab L 0.3, 0.6 and 0.9, to an 8-bit step.

use std::collections::BTreeMap;

use engine::contract::legend::drawn::{legend, Frame, NOT_MEASURED};
use engine::contract::legend::{Legend, LegendKey};
use engine::contract::sim_config::{Horizon, SimConfig, Window};
use engine::contract::stain::preset::graph;
use engine::field::{chazy, Cpu, FieldBackend, RecordBytes, Stored};
use engine::field_service::Body;
use engine::first_slice::{today, Quad};
use engine::quadtree::grid::{assemble_from, Grid};
use engine::quadtree::QuadAddress;
use kernel::chart::Latent;
use kernel::chazy::{
    chazy_class, chazy_final, chazy_q, chazy_status, chazy_structure, hyperradius, Motion,
};
use kernel::payload::{sd_I_max, sd_state, ICDescriptor};
use render::chazy_lane::{self, Chazy, Decided};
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

const SIZE: [usize; 2] = [12, 12];

fn stored() -> Stored {
    stored_at(20.0, SIZE)
}

fn sim_at(t: f64, size: [usize; 2]) -> SimConfig {
    SimConfig {
        horizon: Horizon::at(t),
        ..quad([0.0; 8], size).sim_key()
    }
}

fn stored_at(t: f64, size: [usize; 2]) -> Stored {
    Cpu.stored(&sim_at(t, size), size).expect("the records")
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
                decided: Decided::NotMeasured,
                changed: None,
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
    check_lane(|b| chazy::lane(b, None));
}

negative_control!(
    chazy_lane_is_the_kernels,
    "a lane read of records whose starts are gone differs",
    expected = "the lane is not the kernel's fields",
    check_lane(|b| chazy::lane(
        &RecordBytes {
            ic: b.ic.iter().map(|_| 0).collect(),
            ..b.clone()
        },
        None
    ))
);

/// [`coarse`] of a collided sample, no class's code.
const COLLIDED: u32 = 99;

/// A record's coarse class: its label, a parabolic one read as its hyperbolic neighbour; the collision past them all.
fn coarse(r: &engine::field::Record) -> u32 {
    let state = sd_state(r.sim.packed_a);
    if state == kernel::payload::STATE_COLLISION {
        return COLLIDED;
    }
    class_of(r)
}

/// The coarse class of the motion `r` holds, whatever its state.
fn class_of(r: &engine::field::Record) -> u32 {
    let m = [r.ic.m0, r.ic.m1, r.ic.m2];
    let code = chazy_class(
        m,
        r.sim.r,
        r.sim.p,
        r.sim.E_0,
        chazy::r_0(&r.ic),
        sd_I_max(r.sim.packed_a),
    );
    match code {
        c if c == Motion::Pe.code() => Motion::He.code(),
        c if c == Motion::P.code() || c == Motion::Hp.code() => Motion::H.code(),
        c => c,
    }
}

fn check_changes(lane: fn(&RecordBytes, &RecordBytes) -> Vec<u8>) {
    let (then, now) = (stored_at(10.0, SIZE), stored());
    let changed = |bytes: Vec<u8>| -> Vec<Option<bool>> {
        bytes
            .chunks_exact(chazy_lane::STRIDE)
            .map(|e| {
                let word = |k: usize| u32::from_le_bytes(core::array::from_fn(|i| e[4 * k + i]));
                Chazy::of_words([word(0), word(1), word(2), word(3)])
                    .expect("measured")
                    .changed
            })
            .collect()
    };
    let want: Vec<Option<bool>> = then
        .records
        .iter()
        .zip(&now.records)
        .map(|(a, b)| Some(coarse(a) != coarse(b)))
        .collect();
    let count = want.iter().filter(|c| **c == Some(true)).count();
    println!("{count} of {} changed between 10 and 20", want.len());
    assert!(count > 0 && count < want.len(), "nothing to tell apart");
    assert!(
        changed(lane(&now.bytes(), &then.bytes())) == want,
        "the lane marks other samples than those whose class changed"
    );
    let mut elsewhere = then.bytes();
    elsewhere.ic[0] ^= 1;
    assert!(
        changed(lane(&now.bytes(), &elsewhere))
            .iter()
            .all(Option::is_none),
        "samples that started elsewhere are compared"
    );
}

#[test]
fn chazy_lane_says_what_changed() {
    check_changes(|now, then| chazy::lane(now, Some(then)));
}

negative_control!(
    chazy_lane_says_what_changed,
    "a playhead compared with itself changes nothing",
    expected = "the lane marks other samples",
    check_changes(|now, _| chazy::lane(now, Some(now)))
);

/// Half the samples of a picture at 20 standing at 15, every copy of a sample alike, against pictures at 15 and at 10:
/// each is compared with the one before its own time. Many copies, so the lane is made in several parts.
fn check_late(lane: fn(&RecordBytes, &chazy::Before) -> Vec<u8>) {
    let [first, then, now] = [10.0, 15.0, 20.0].map(|t| stored_at(t, SIZE));
    let checker = engine::checkerboard::Checker::at(QuadAddress::root(), SIZE, 160);
    let late: Vec<bool> = (0..now.records.len())
        .map(|i| !checker.marches(i))
        .collect();
    let mut mixed = now.clone();
    let mut want = Vec::new();
    for (i, &late) in late.iter().enumerate() {
        let (own, before) = if late { (&then, &first) } else { (&now, &then) };
        mixed.records[i] = own.records[i];
        want.push(coarse(&own.records[i]) != coarse(&before.records[i]));
    }
    for kind in [false, true] {
        let changed = (0..want.len()).filter(|&i| late[i] == kind && want[i]);
        assert!(changed.count() > 0, "nothing to tell apart, late {kind}");
    }
    let copies = 41;
    let many = |s: &Stored| {
        let b = s.bytes();
        RecordBytes {
            simstate: b.simstate.repeat(copies),
            word: b.word,
            ic: b.ic.repeat(copies),
        }
    };
    let got: Vec<Option<bool>> = lane(
        &many(&mixed),
        &chazy::Before {
            playhead: Some(&many(&then)),
            late_playhead: Some(&many(&first)),
            late: &late,
        },
    )
    .chunks_exact(chazy_lane::STRIDE)
    .map(|e| {
        let word = |k: usize| u32::from_le_bytes(core::array::from_fn(|i| e[4 * k + i]));
        Chazy::of_words([word(0), word(1), word(2), word(3)])
            .expect("measured")
            .changed
    })
    .collect();
    let want: Vec<Option<bool>> = want.into_iter().map(Some).collect();
    assert!(
        got == want.repeat(copies),
        "a sample is compared with another playhead than the one before its own"
    );
}

#[test]
fn chazy_lane_compares_late_samples_with_the_playhead_before_theirs() {
    check_late(chazy::lane_since);
}

negative_control!(
    chazy_lane_compares_late_samples_with_the_playhead_before_theirs,
    "every sample compared with the picture's playhead before",
    expected = "a sample is compared with another playhead",
    check_late(|now, before| chazy::lane(now, before.playhead))
);

const COARSE: [usize; 2] = [8, 8];

/// `late` is added to each time of decision, in landings.
fn check_decided(late: u32) {
    let step = f64::from(kernel::regularisation::sync::delta_sync::<f32>());
    let (run, decided) = chazy::decided(&sim_at(12.0, COARSE), COARSE).expect("the run");
    assert!(
        run.bytes() == stored_at(12.0, COARSE).bytes(),
        "another run's records"
    );
    let last: Vec<u32> = run.records.iter().map(coarse).collect();
    let committed =
        |c: u32| c == Motion::He.code() || c == Motion::H.code() || c == Motion::BStable.code();
    let mut landings: Vec<(usize, u32)> = Vec::new();
    for (i, d) in decided.iter().enumerate() {
        match d {
            Decided::At(t) => landings.push((i, (f64::from(*t) / step).round() as u32 + late)),
            Decided::Never => assert!(!committed(last[i]), "sample {i} is committed, undated"),
            Decided::NotMeasured => panic!("sample {i} was not measured"),
        }
    }
    println!("{} of {} decided by 12", landings.len(), decided.len());
    // The three latest: an early one may be committed before the shortest horizon a run takes.
    landings.sort_by_key(|(_, k)| core::cmp::Reverse(*k));
    let latest = &landings[..landings.len().min(3)];
    assert!(latest.len() == 3 && latest[2].1 > 8, "too few to check");
    for &(i, k) in latest {
        let at = |k: u32| coarse(&stored_at(f64::from(k) * step, COARSE).records[i]);
        assert!(committed(last[i]), "sample {i} is decided, uncommitted");
        assert_eq!(at(k), last[i], "sample {i} at the time given");
        assert_ne!(
            at(k - 1),
            last[i],
            "sample {i} was decided a landing before"
        );
    }
}

#[test]
fn chazy_decided_by_shorter_runs() {
    check_decided(0);
}

negative_control!(
    chazy_decided_by_shorter_runs,
    "times two landings late were decided before",
    expected = "was decided a landing before",
    check_decided(2)
);

/// `date` is given what the run says of each collided sample in a committed class.
fn check_collided(date: fn(Decided) -> Decided) {
    let mut sim = sim_at(12.0, COARSE);
    // Large enough that some collide after their class is committed.
    sim.collision.r_coll = 0.01;
    let (run, decided) = chazy::decided(&sim, COARSE).expect("the run");
    let committed = [Motion::He.code(), Motion::H.code(), Motion::BStable.code()];
    let mut classed = 0;
    for (r, d) in run.records.iter().zip(decided) {
        if coarse(r) == COLLIDED && committed.contains(&class_of(r)) {
            classed += 1;
            assert_eq!(date(d), Decided::Never, "a collision is dated");
        }
    }
    println!("{classed} collided in a committed class");
    assert!(classed > 0, "no collision has a class to date");
}

#[test]
fn chazy_decided_dates_no_collision() {
    check_collided(|d| d);
}

negative_control!(
    chazy_decided_dates_no_collision,
    "the time the class was committed, the collision ignored",
    expected = "a collision is dated",
    check_collided(|_| Decided::At(1.0))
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

/// A picture of two quads, the first still to come if `missing`: its samples have no class, in the lane or a legend.
fn check_to_come(missing: bool) {
    let n = COARSE[0];
    let grid = Grid {
        level: 0,
        first: [0, 0],
        across: [2, 1],
    };
    let body = Body::Stored(stored_at(12.0, COARSE));
    let part = Some((&body, [0.0, 0.0, 1.0, 1.0]));
    let first = if missing { None } else { part };
    let Some(Body::Stored(picture)) = assemble_from(&grid, n, &[first, part]) else {
        panic!("not a picture of records");
    };
    let known: Vec<bool> = chazy::lane(&picture.bytes(), None)
        .chunks_exact(chazy_lane::STRIDE)
        .map(|e| {
            let word = |k: usize| u32::from_le_bytes(core::array::from_fn(|i| e[4 * k + i]));
            Chazy::of_words([word(0), word(1), word(2), word(3)]).is_some()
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

/// The time stains' keys: the classes, then what each adds. `pale` is the time the bar starts at.
fn check_time_legends(pale: f64) {
    let s = stored();
    let of = |name: &str| legend_of(name, &s, true, &vec![1; s.records.len()], 3).keys;
    let labels = |k: &LegendKey| match k {
        LegendKey::Categorical { title, entries, .. } => {
            let mut out = vec![title.clone()];
            out.extend(entries.iter().map(|e| e.label.clone()));
            out
        }
        k => panic!("not a key of classes: {k:?}"),
    };
    let flat = labels(&of("chazy_final_energy")[0]);

    let decided = of("chazy_when_decided");
    assert_eq!((decided.len(), labels(&decided[0])), (3, flat.clone()));
    let LegendKey::Ramp {
        lo, hi, samples, ..
    } = &decided[1]
    else {
        panic!("no bar of times: {:?}", decided[1]);
    };
    assert_eq!([*lo, *hi], [pale, 800.0].map(f64::log10), "the bar's ends");
    for (got, l) in samples.iter().zip([0.9f64, 0.6, 0.3]) {
        let grey = render::colour::outcome::encode8(l * l * l);
        assert!(got.iter().all(|c| c.abs_diff(grey) <= 1), "{got:?} at {l}");
    }
    let undecided = ["undecided", "not by the end of the run", NOT_MEASURED];
    assert_eq!(labels(&decided[2]), undecided);

    let changed = of("chazy_just_changed");
    assert_eq!((changed.len(), labels(&changed[0])), (2, flat));
    let marks = [
        "since the previous playhead",
        "changed",
        "no previous playhead",
    ];
    assert_eq!(labels(&changed[1]), marks);
}

#[test]
fn chazy_time_legends() {
    check_time_legends(10.0);
}

negative_control!(
    chazy_time_legends,
    "a bar that starts at another time",
    expected = "the bar's ends",
    check_time_legends(20.0)
);
