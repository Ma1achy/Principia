//! The recorded f32 horizon and what reads it (`validation::f32_horizon`), and the atlas's march of a pixel against the
//! inspector's two traces of it, all on the survey's lanes on the CPU: no adapter, no kernel build. The device's
//! measurement is `f32_horizon_gpu`'s.
//!
//! **Criteria.**
//! - `crosscheck_horizon_gate`: the committed record keeps a row for the host and for every Tier N backend, the host's
//!   and lavapipe's, the GPU kernel's, measured. On two held-out pixels a chart, marched on the host past every recorded `t_max(f32)`, and under each
//!   measured row, every landing at or past its horizon reads "not applicable", whatever its chord, and none before it does; under a backend with no measured row every
//!   landing reads "not measured". How many pixels pass, are explained or are not is printed, never asserted. Controls: a
//!   check with no horizon, and one that reads an unmeasured backend's row as the host's.
//! - `f32_horizon_occupant`: the recorded horizon is read for a march under the occupant it was measured with, and a march
//!   under another reads none. Control: the row read by its backend alone.
//! - `f32_horizon_enough`: a record whose smallest tenth rests on 4 pairs is refused and one resting on 5 is not.
//!   Control: 5 taken for the 4.
//! - `f32_horizon_counts`: of twenty pairs parting at known landings, the tenth and the half are read where they are by
//!   hand, a pair that ended early leaves the count only from there, and a mark never reached by a tenth gives none.
//!   Control: the ended pairs left in the count.
//! - `atlas_vs_inspector`: the centre pixel of each first-slice chart's home quad, to `T = 2`, inside the recorded
//!   horizon. The atlas's path (the quad's forward table narrowed, marched in the register's chunks) and the inspector's
//!   f32 trace decode and end in the same bits. The atlas's record is the inspector's f64 decode within Tier N's measured
//!   `decode_ic` tolerance; at every landing the f32 state is the f64 trace's within Tier N's onset, 10⁻³ relative, and
//!   the fates agree. The onset and not the trajectory row's `c·n²`: past some twenty steps that bound is the looser one.
//!   Control: the inspector opened a tenth of the window away.

use std::path::{Path, PathBuf};

use engine::contract::sim_config::{Integrator, Regularisation, SimConfig, Stepper};
use engine::first_slice::{forward_table, narrow, uniforms_for, SliceChart};
use engine::flat_grid::{cpu_rounds, survey_uniforms, Chunk, Slots};
use engine::inspector::gpu_trace::{Landing, OnHost, FAITHFUL, PARTED};
use engine::inspector::traces::{traces, Mode};
use engine::variants::plain_lane;
use kernel::chart::{ChartDecode, InvariantLE, Latent, ShapeSphere};
use kernel::payload::{sd_detail, sd_state};
use kernel::stage::survey::{load_mark, load_state};
use validation::f32_horizon::{
    compare, crosscheck, key, reached, report, starts, Record, Verdict, CHECK_SEED, ENOUGH, HOST,
    TENTH,
};
use validation::first_slice::{Preset, GRIDS};
use validation::gate::tier_n;
use validation::harness::tier_n::{relative, BACKENDS, ONSET};
use validation::negative_control;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn record() -> Record {
    Record::read(&root()).unwrap_or_else(|e| panic!("{e}"))
}

/// `read` is the horizon the check reads for a measured row, given the recorded one; `unmeasured` the one it reads for a
/// backend never measured.
fn check_gate(read: fn(f64) -> f64, unmeasured: fn(&Record, &str) -> Option<f64>) {
    let record = record();
    let rows: Vec<&str> = record.rows.iter().map(|r| r.backend.as_str()).collect();
    let every: Vec<&str> = std::iter::once(HOST).chain(BACKENDS).collect();
    assert_eq!(rows, every, "a row a backend");
    let recorded: Vec<(&str, f64)> = rows
        .iter()
        .filter_map(|b| Some((*b, of(&record, b)?)))
        .collect();
    for needed in [HOST, "vulkan-lavapipe"] {
        assert!(
            recorded.iter().any(|r| r.0 == needed),
            "{needed}'s row is not measured"
        );
    }
    let sim = key(recorded.iter().map(|r| r.1).fold(0.0, f64::max) + 1.0);
    let quantum = sim.horizon.delta_sync;
    let compared = compare(
        &OnHost,
        &sim,
        &starts(CHECK_SEED, [2; 5]).expect("the held-out pixels"),
    )
    .expect("the runs");
    for (backend, recorded) in recorded {
        let horizon = Some(read(recorded));
        println!(
            "{backend}'s t_max(f32) = {recorded}, read on the host's runs\n{}",
            report(horizon, quantum, &compared).0
        );
        let (mut before, mut past) = (0, 0);
        for c in &compared {
            for (t, chord, _, verdict) in crosscheck(horizon, quantum, c) {
                if t < recorded {
                    before += 1;
                    assert_ne!(verdict, Verdict::NotApplicable, "t = {t} is inside");
                    assert_ne!(verdict, Verdict::NotMeasured, "{backend} is measured");
                } else {
                    past += 1;
                    assert_eq!(
                        verdict,
                        Verdict::NotApplicable,
                        "a chord of {chord:.1e} read past the horizon, at t = {t}"
                    );
                }
            }
        }
        assert!(before > 0 && past > 0, "{before} before, {past} past");
    }
    let none = Record::default().with(HOST, record.measured(HOST).expect("measured").clone());
    for c in &compared {
        for (t, _, _, verdict) in crosscheck(unmeasured(&none, "metal"), quantum, c) {
            assert_eq!(
                verdict,
                Verdict::NotMeasured,
                "an unmeasured backend is checked at t = {t}"
            );
        }
    }
}

fn of(record: &Record, backend: &str) -> Option<f64> {
    record.horizon(backend, &key(1.0))
}

#[test]
fn crosscheck_horizon_gate() {
    check_gate(|h| h, of);
}

#[cfg(feature = "controls")]
mod no_horizon {
    use super::*;
    negative_control!(
        crosscheck_horizon_gate,
        "the check compares at any time",
        expected = "read past the horizon",
        check_gate(|_| f64::INFINITY, of)
    );
}

#[cfg(feature = "controls")]
mod borrowed_row {
    use super::*;
    negative_control!(
        crosscheck_horizon_gate,
        "an unmeasured backend takes the host's horizon",
        expected = "an unmeasured backend is checked",
        check_gate(|h| h, |r, _| of(r, HOST))
    );
}

fn check_occupant(read: fn(&Record, &SimConfig) -> Option<f64>) {
    let record = record();
    let own = key(1.0);
    let other = SimConfig {
        integrator: Integrator {
            regularisation: Regularisation::None,
            stepper: Stepper::Kdk,
        },
        ..own.clone()
    };
    assert!(read(&record, &own).is_some(), "its own occupant's row");
    assert_eq!(
        read(&record, &other),
        None,
        "a horizon measured under another occupant is read"
    );
}

#[test]
fn f32_horizon_occupant() {
    check_occupant(|r, sim| r.horizon(HOST, sim));
}

negative_control!(
    f32_horizon_occupant,
    "the row read by its backend alone",
    expected = "a horizon measured under another occupant is read",
    check_occupant(|r, _| r
        .measured(HOST)
        .map(validation::f32_horizon::Measured::horizon))
);

/// `few` is the count that must be refused.
fn check_enough(few: usize) {
    let parsed = |behind: usize| {
        let mut record = record();
        let row = record.rows[0].measured.as_mut().expect("the host's row");
        let first = row.horizon();
        for c in &mut row.charts {
            if c.tenth[0] == Some(first) {
                c.counts[0].as_mut().expect("its counts")[0] = behind;
            }
        }
        Record::parse(&record.render())
    };
    parsed(ENOUGH).expect("a row resting on enough pairs");
    let refused = parsed(few).expect_err("a row resting on few pairs is taken");
    assert!(
        refused.contains(&format!("rests on {few} pairs")),
        "{refused}"
    );
}

#[test]
fn f32_horizon_enough() {
    check_enough(4);
}

negative_control!(
    f32_horizon_enough,
    "five pairs required to be refused",
    expected = "a row resting on few pairs is taken",
    check_enough(5)
);

/// `ended` is the landing the pair that ended at 2 is counted up to.
fn check_counts(ended: u32) {
    // Nineteen pairs compared to landing 40, those from 5 to 14 past the mark at their own index, and one ended at 2.
    let mut pairs: Vec<(Option<u32>, u32)> = (0..19)
        .map(|i| ((5..15).contains(&i).then_some(i), 40))
        .collect();
    pairs.push((None, ended));
    // Of 19: two past is over a tenth (1.9), ten over a half (9.5). Of 20, two is a tenth and no more.
    assert_eq!(reached(&pairs, TENTH), Some(6), "a tenth");
    assert_eq!(reached(&pairs, 0.5), Some(14), "a half");
    assert_eq!(reached(&pairs, 0.6), None);
    assert_eq!(reached(&[(None, 40); 5], TENTH), None);
    assert_eq!(reached(&[], TENTH), None);
}

#[test]
fn f32_horizon_counts() {
    check_counts(2);
}

negative_control!(
    f32_horizon_counts,
    "a pair whose run ended is counted as still compared",
    expected = "a tenth",
    check_counts(40)
);

fn state(l: &Landing) -> [Vec<f64>; 2] {
    [
        l.r.iter().flatten().copied().collect(),
        l.p.iter().flatten().copied().collect(),
    ]
}

/// The inspector opened at the atlas's pixel moved by `moved` along `u`.
fn check_atlas<C>(name: &str, moved: f64)
where
    C: Preset + SliceChart + ChartDecode + Send + Sync,
    f64: From<C::Param>,
{
    let t = 2.0;
    let recorded = of(&record(), HOST).expect("the host's row is measured");
    assert!(t < recorded, "T = {t} is not inside {recorded}");
    let tolerance = tier_n::read(&root())
        .expect("the tolerance file")
        .row("vulkan-lavapipe", "f64", "decode_ic")
        .expect("the row")
        .tolerance;

    let quad = C::quad(GRIDS[0], [1, 1]);
    let sim = SimConfig {
        horizon: engine::contract::sim_config::Horizon::at(t),
        ..quad.sim_key()
    };
    let march = uniforms_for(&sim).expect("a key");
    let ic = narrow(&forward_table(&quad).expect("a table")[0]);
    let mut slots = Slots::default();
    slots.push(&ic, None, march.radius, march.loop_values.horizon_steps);
    let u = Chunk::MARCH.applied_to(
        survey_uniforms(&march, 1).expect("uniforms"),
        sim.integrator,
    );
    let lane = plain_lane(sim.integrator).expect("a lane");
    let (atlas, _) = cpu_rounds(lane, &u, &march.loop_values.thresholds, &slots, |_, _| true);
    let mark = load_mark(&atlas.marks, 0).mark;
    let ended = load_state(&atlas.states, 0).packed_a;

    let [x, y] = quad.uv(0);
    let seen = traces(
        &OnHost,
        (&quad.chart, [x + moved, y]),
        &sim,
        Mode::MatchIntegrator,
        (FAITHFUL, PARTED),
        &|| false,
    )
    .expect("the traces")
    .expect("not stopped");

    let wide = |v: [[f32; 2]; 3]| v.map(|x| x.map(f64::from));
    assert_eq!(
        (seen.f32.ic.r, seen.f32.ic.p),
        (wide(ic.r), wide(ic.p)),
        "{name}: the inspector's pixel is not the atlas's"
    );
    let last = seen.f32.landings.last().expect("a landing");
    assert_eq!(
        (last.k, last.r, last.p),
        (mark.k, wide(mark.r), wide(mark.p))
    );
    assert_eq!(
        (seen.f32.state, seen.f32.detail),
        (sd_state(ended), sd_detail(ended))
    );
    assert_eq!(
        (seen.f32.state, seen.f32.detail),
        (seen.f64.state, seen.f64.detail),
        "{name}: the fates"
    );
    assert_eq!(seen.f32.landings.len(), seen.f64.landings.len());
    let mut worst = 0.0f64;
    for (a, b) in seen.f32.landings.iter().zip(&seen.f64.landings) {
        let (a, b) = (state(a), state(b));
        let e = relative(&a[0], &b[0]).max(relative(&a[1], &b[1]));
        assert!(!e.is_nan(), "{name}: a NaN error");
        if worst == 0.0 {
            assert!(e <= tolerance, "{name}: the decode is {e:.3e} off");
        }
        worst = worst.max(e).max(f64::MIN_POSITIVE);
    }
    println!(
        "{name}: atlas and inspector to t = {t}: largest relative state error {worst:.3e} (at most {ONSET:e}), {} landings",
        seen.f32.landings.len()
    );
    assert!(worst <= ONSET, "{name}: {worst:.3e} apart");
}

fn check_every_atlas(moved: f64) {
    check_atlas::<Latent<f32>>("latent", moved);
    check_atlas::<ShapeSphere<f32>>("shape sphere", moved);
    check_atlas::<InvariantLE<f32>>("L_z-E", moved);
}

#[test]
fn atlas_vs_inspector() {
    check_every_atlas(0.0);
}

negative_control!(
    atlas_vs_inspector,
    "the inspector opened a tenth of the window from the atlas's pixel",
    expected = "the inspector's pixel is not the atlas's",
    check_every_atlas(0.1)
);
