//! A quad at a landing: the records a quad job delivers when the playhead is short of the horizon. Pass criteria, written
//! before the runs:
//!
//! - **The playhead's landing** is the latest landing of the sim key's grid at or before the playhead: on a horizon of
//!   2 (16 landings of `Δ_sync = 1/8`), `t = −1`, 0 and 0.124 are landing 0, 0.125 is 1, 1 is 8, 1.99 is 15, and 2, 3
//!   and NaN are the horizon (`None`). Control: a rule that rounds up reads 0.124 as landing 1.
//! - **The horizon's end is the horizon.** On a horizon of 2.1249, short of a landing (its top rounds up to the
//!   stored tick at 2.125, landing 17), a playhead at 2.1249 or past it is at the horizon (`None`), and one at 2.124 is
//!   at landing 16. Control: the floor alone reads 2.1249 as landing 16.
//! - **On a `Δ_sync` with no exact f32 value the landing is the readout's boundary.** On a horizon of 12 at
//!   `Δ_sync = 0.1`, the playhead at 10 is landing 100 and at 0.5 landing 5, and at every `k·0.1` short of the horizon
//!   it is the boundary Time's readout names ([`crate::time_coordinate::index_at_or_before`] on the f64 `Δ_sync`).
//!   Control: the floor on the march's f32 `Δ_sync` reads 10 as landing 99.
//! - **A landing's records are the march's at that landing.** A 4 × 4 quad of the start plane at landing `k` of a
//!   horizon of 2 holds, for every sample, the outcome, the stored `SimState` word for word and the free-group word that
//!   the column march of the horizon's run stores on its row `k` (`Slot::want`), for `k` = 0, 7 and 15. Control: the
//!   horizon's records (landing `None`) are not row 7's.
//! - **Each source delivers the landing asked for.** A job at landing 7 through the threaded march and through the
//!   stepped march delivers [`Cpu`]'s records at landing 7, byte for byte. Controls: each source with its landing
//!   ignored delivers another body.
//! - **The cache keeps each landing apart.** A quad held at landing 3 is not served for landing 4 or for the horizon.
//!   Control: a cache whose lookup ignores the landing serves it.
//! - **The landing grid is the sim key's Δ_sync.** On a horizon of 2 at `Δ_sync = 1/4` (8 landings), `t` = 0.124 and
//!   0.249 are landing 0, 0.25 is 1, 1 is 4, 1.99 is 7, and 2 is the horizon; a 4 × 4 quad at landing `k` = 0, 3 and 7
//!   holds the column march's row `k` of that grid, sample for sample. Controls: a rule on the default grid reads 0.249
//!   as landing 1; the default grid's rows are not the quad's at landing 3.
//! - **A job on the way is kept, one past the playhead dropped.** With the playhead's landing at 5 and the root quad
//!   wanted, a job of that quad at landing 3 is kept, one at landing 9 and one at the horizon are cancelled, and the
//!   quad is asked for at landing 5. Control: the same jobs with the playhead at landing 2 cancel the job at 3.

use std::sync::Arc;

use super::cache::{QuadCache, QuadKey, Source};
use super::march::{Stepped, Threaded};
use super::planner::{self, Camera, JobId, Now, QuadSource, Request, Settings, Wanted};
use super::{playhead_landing, Quad, QuadAddress};
use crate::contract::sim_config::{Horizon, SimConfig, Window};
use crate::field::record::NoTap;
use crate::field::{Cancel, Cpu, FieldBackend, Marcher, Outcome, Stored};
use crate::field_service::Body;
use crate::first_slice::Quad as SliceQuad;
use kernel::chart::Latent;

const N: usize = 4;

/// One sample's records as a row holds them: its outcome, `SimState` words and word.
type Row = (Outcome, Vec<u32>, [u32; 4]);

/// The start plane's sim key at horizon `t`: `z₀ = 0`, the first two latent axes.
fn sim(t: f64) -> SimConfig {
    sim_on(Horizon::at(t))
}

/// The start plane's sim key on the clock `horizon`.
fn sim_on(horizon: Horizon) -> SimConfig {
    let e = |k: usize| core::array::from_fn(|i| if i == k { 1.0f32 } else { 0.0 });
    let quad = SliceQuad {
        chart: Latent {
            z0: [0.0; 8],
            q1: e(0),
            q2: e(1),
        },
        window: Window::SQUARE,
        size: [1, 1],
    };
    SimConfig {
        horizon,
        ..quad.sim_key()
    }
}

// --- the playhead's landing ---------------------------------------------------------------------------------------

fn check_playhead_landing(rule: &dyn Fn(&SimConfig, f64) -> Option<u32>) {
    let key = sim(2.0);
    let cases = [
        (-1.0, Some(0)),
        (0.0, Some(0)),
        (0.124, Some(0)),
        (0.125, Some(1)),
        (1.0, Some(8)),
        (1.99, Some(15)),
        (2.0, None),
        (3.0, None),
        (f64::NAN, None),
    ];
    for (t, want) in cases {
        assert_eq!(
            rule(&key, t),
            want,
            "the playhead at {t} is not at landing {want:?}"
        );
    }
}

#[test]
fn landing_the_playheads_is_the_latest_at_or_before() {
    check_playhead_landing(&playhead_landing);
}

validation::negative_control!(
    landing_the_playheads_is_the_latest_at_or_before,
    "a rule that rounds up",
    expected = "the playhead at 0.124 is not at landing Some(0)",
    check_playhead_landing(&|sim, t| {
        if t.is_finite() && (0.0..2.0).contains(&t) {
            Some((t / 0.125).ceil() as u32)
        } else {
            playhead_landing(sim, t)
        }
    })
);

/// `rule` places the playhead on a horizon just short of a landing.
fn check_horizon_end(rule: &dyn Fn(&SimConfig, f64) -> Option<u32>) {
    let key = sim(2.1249);
    for (t, want) in [(2.124, Some(16)), (2.1249, None), (2.2, None)] {
        assert_eq!(
            rule(&key, t),
            want,
            "on the horizon 2.1249 the playhead at {t} is not at landing {want:?}"
        );
    }
}

#[test]
fn landing_the_horizons_end_is_the_horizon() {
    check_horizon_end(&playhead_landing);
}

validation::negative_control!(
    landing_the_horizons_end_is_the_horizon,
    "the floor alone",
    expected = "on the horizon 2.1249 the playhead at 2.1249 is not at landing None",
    check_horizon_end(&crate::quadtree::floored_landing)
);

/// The floor on the march's f32 `Δ_sync` widened to f64: a control's.
#[cfg(feature = "controls")]
fn f32_floor(sim: &SimConfig, t: f64) -> Option<u32> {
    if t >= sim.horizon.t {
        return None;
    }
    let key = crate::first_slice::uniforms_for(sim).ok()?;
    let grid = crate::field::record::Grid::of(&key);
    let k = crate::time_coordinate::index_at_or_before(f64::from(grid.quantum()), t).ok()?;
    (k < u64::from(grid.steps())).then_some(k as u32)
}

fn check_tenth_grid(rule: &dyn Fn(&SimConfig, f64) -> Option<u32>) {
    let key = sim_on(Horizon {
        t: 12.0,
        delta_sync: 0.1,
    });
    for (t, want) in [(10.0, 100), (0.5, 5)] {
        assert_eq!(
            rule(&key, t),
            Some(want),
            "at Δ_sync 0.1 the playhead at {t} is not at landing {want}"
        );
    }
    for k in 0..120u32 {
        let t = f64::from(k) * 0.1;
        let readout = crate::time_coordinate::index_at_or_before(0.1, t).expect("a boundary");
        assert_eq!(
            rule(&key, t).map(u64::from),
            Some(readout),
            "at Δ_sync 0.1 the playhead at {t} is not on the readout's boundary {readout}"
        );
    }
}

#[test]
fn landing_a_non_dyadic_grid_is_the_readouts_boundary() {
    check_tenth_grid(&playhead_landing);
}

#[cfg(feature = "controls")]
mod landing_f32_floor {
    use super::*;
    validation::negative_control!(
        landing_a_non_dyadic_grid_is_the_readouts_boundary,
        "the floor on the march's f32 Δ_sync",
        expected = "at Δ_sync 0.1 the playhead at 10 is not at landing 100",
        check_tenth_grid(&f32_floor)
    );
}

// --- a landing's records ------------------------------------------------------------------------------------------

/// What each sample stores on row `k` of the column march of `key`'s horizon run: its outcome, `SimState` words and
/// word.
fn column_row(key: &SimConfig, k: u32) -> Vec<Row> {
    let marcher = Marcher::new(key, [N; 2], true).expect("the start plane's marcher");
    (0..marcher.len())
        .map(|i| {
            let (mut slot, _) = marcher.begin(i, 0).expect("a sample begun");
            slot.want(&[k]).expect("a row on the horizon's grid");
            slot.go(u32::MAX, &mut NoTap);
            let rows = slot.take();
            let (row, s) = rows.first().copied().expect("the row asked for");
            assert_eq!(row, k, "the column stopped on row {row}, not {k}");
            (s.outcome, crate::synthetic::simstate_words(&s.sim), s.word)
        })
        .collect()
}

/// The same per sample for a body of records.
fn of_stored(stored: &Stored) -> Vec<Row> {
    stored
        .field
        .outcomes
        .iter()
        .zip(&stored.records)
        .map(|(o, r)| (*o, crate::synthetic::simstate_words(&r.sim), r.word))
        .collect()
}

fn at(key: &SimConfig, landing: Option<u32>) -> Stored {
    Cpu.stored_at(key, [N; 2], 0, landing, &Cancel::new())
        .expect("the start plane's quad")
        .expect("a job nothing cancelled")
}

/// `records(k)` is each sample's records at landing `k`, checked against the column's row `k`.
fn check_landing_rows(records: &dyn Fn(&SimConfig, u32) -> Stored) {
    let key = sim(2.0);
    for k in [0, 7, 15] {
        let got = of_stored(&records(&key, k));
        let row = column_row(&key, k);
        assert_eq!(
            got.len(),
            row.len(),
            "landing {k}'s quad has {} samples, the column {}",
            got.len(),
            row.len()
        );
        for (i, (g, r)) in got.iter().zip(&row).enumerate() {
            assert_eq!(
                g, r,
                "landing {k}'s records are not the column's row {k} at sample {i}"
            );
        }
    }
}

#[test]
fn landing_records_are_the_columns_rows() {
    check_landing_rows(&|key, k| at(key, Some(k)));
}

validation::negative_control!(
    landing_records_are_the_columns_rows,
    "the horizon's records read as a landing's",
    expected = "landing 0's records are not the column's row 0",
    check_landing_rows(&|key, _| at(key, None))
);

// --- another Δ_sync -------------------------------------------------------------------------------------------------

/// The start plane at horizon 2 on a grid of `Δ_sync = 1/4`.
fn quarter() -> SimConfig {
    sim_on(Horizon {
        t: 2.0,
        delta_sync: 0.25,
    })
}

/// `rule` places the playhead on the quarter grid, and `rows(k)` is the column's row `k` the quad at landing `k` of
/// that grid is checked against.
fn check_quarter(rule: &dyn Fn(&SimConfig, f64) -> Option<u32>, rows: &dyn Fn(u32) -> Vec<Row>) {
    let key = quarter();
    for (t, want) in [
        (0.124, Some(0)),
        (0.249, Some(0)),
        (0.25, Some(1)),
        (1.0, Some(4)),
        (1.99, Some(7)),
        (2.0, None),
    ] {
        assert_eq!(
            rule(&key, t),
            want,
            "at Δ_sync 1/4 the playhead at {t} is not at landing {want:?}"
        );
    }
    for k in [0, 3, 7] {
        assert!(
            of_stored(&at(&key, Some(k))) == rows(k),
            "at Δ_sync 1/4 landing {k}'s records are not the column's row {k}"
        );
    }
}

#[test]
fn landing_the_grid_is_the_sim_keys_delta_sync() {
    check_quarter(&playhead_landing, &|k| column_row(&quarter(), k));
}

#[cfg(feature = "controls")]
mod landing_on_the_default_grid {
    use super::*;

    validation::negative_control!(
        landing_the_grid_is_the_sim_keys_delta_sync,
        "a playhead rule on the default grid",
        expected = "at Δ_sync 1/4 the playhead at 0.249 is not at landing Some(0)",
        check_quarter(&|_, t| playhead_landing(&sim(2.0), t), &|k| {
            column_row(&quarter(), k)
        })
    );
}

#[cfg(feature = "controls")]
mod landing_the_default_grids_rows {
    use super::*;

    validation::negative_control!(
        landing_the_grid_is_the_sim_keys_delta_sync,
        "the default grid's rows",
        expected = "at Δ_sync 1/4 landing 3's records are not the column's row 3",
        check_quarter(&playhead_landing, &|k| column_row(&sim(2.0), k))
    );
}

// --- the sources --------------------------------------------------------------------------------------------------

fn request(key: &SimConfig, landing: Option<u32>) -> Request {
    let quad = Quad::root(N);
    Request {
        quad,
        sim: quad.sim(key),
        key: QuadKey::from(key, &quad, Source::cpu()).at_landing(landing),
    }
}

/// The body `source` delivers for the root quad at landing 7, its payload bytes.
fn delivered(mut source: impl QuadSource) -> Vec<u8> {
    let key = sim(2.0);
    let job = source.submit(&request(&key, Some(7)));
    let end = std::time::Instant::now() + std::time::Duration::from_secs(120);
    while std::time::Instant::now() < end {
        if let Some(d) = source.poll(1).into_iter().find(|d| d.job == job) {
            return match d.result.expect("the job's body") {
                Body::Stored(s) => {
                    let b = s.bytes();
                    [b.simstate, b.word, b.ic].concat()
                }
                Body::Outcomes { .. } => panic!("a body with no records"),
            };
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    panic!("the job never finished");
}

fn expected_bytes() -> Vec<u8> {
    let quad = Quad::root(N);
    let b = at(&quad.sim(&sim(2.0)), Some(7)).bytes();
    [b.simstate, b.word, b.ic].concat()
}

fn check_source(source: impl QuadSource, which: &str) {
    assert!(
        delivered(source) == expected_bytes(),
        "the {which} march delivers another landing's records"
    );
}

#[test]
fn landing_each_source_delivers_the_landing_asked_for() {
    check_source(Threaded::with_workers(Arc::new(Cpu), 1), "threaded");
    check_source(Stepped::new(64), "stepped");
}

#[cfg(feature = "controls")]
mod landing_threaded_ignoring_it {
    use super::*;

    validation::negative_control!(
        landing_each_source_delivers_the_landing_asked_for,
        "the threaded march with its landing ignored",
        expected = "the threaded march delivers another landing's records",
        check_source(
            Threaded::faulty(
                Arc::new(Cpu),
                1,
                crate::quadtree::march::Fault::IgnoreLanding
            ),
            "threaded"
        )
    );
}

#[cfg(feature = "controls")]
mod landing_stepped_ignoring_it {
    use super::*;

    validation::negative_control!(
        landing_each_source_delivers_the_landing_asked_for,
        "the stepped march with its landing ignored",
        expected = "the stepped march delivers another landing's records",
        check_source(
            Stepped::faulty(64, crate::quadtree::march::Fault::IgnoreLanding),
            "stepped"
        )
    );
}

// --- the cache ----------------------------------------------------------------------------------------------------

fn check_landings_cached(mut cache: QuadCache) {
    let key = sim(2.0);
    let quad = Quad::root(N);
    let at = |landing| QuadKey::from(&key, &quad, Source::cpu()).at_landing(landing);
    let body = Body::Stored(self::at(&quad.sim(&key), Some(3)));
    assert!(cache.insert(at(Some(3)), body), "landing 3 was not kept");
    assert!(cache.contains(&at(Some(3))), "landing 3 is not served");
    assert!(
        !cache.contains(&at(Some(4))),
        "landing 4 is served landing 3's quad"
    );
    assert!(
        !cache.contains(&at(None)),
        "the horizon is served landing 3's quad"
    );
}

#[test]
fn landing_the_cache_keeps_each_landing_apart() {
    check_landings_cached(QuadCache::default());
}

validation::negative_control!(
    landing_the_cache_keeps_each_landing_apart,
    "a cache whose lookup ignores the landing",
    expected = "landing 4 is served landing 3's quad",
    check_landings_cached(QuadCache::faulty(
        crate::quadtree::cache::BUDGET,
        crate::quadtree::cache::Fault::IgnoreLanding
    ))
);

// --- the planner --------------------------------------------------------------------------------------------------

/// The root quad wanted with the playhead at `playhead`, and jobs of it in flight at landings 3, 9 and the horizon:
/// which are kept and at what landing the quad is asked for.
fn check_on_the_way(playhead: u32) {
    let key = sim(2.0);
    let quad = Quad::root(N);
    let at = |landing| QuadKey::from(&key, &quad, Source::cpu()).at_landing(landing);
    let in_flight = [
        (JobId(1), at(Some(3))),
        (JobId(2), at(Some(9))),
        (JobId(3), at(None)),
    ];
    let settings = Settings {
        landing: Some(playhead),
        ..Settings::default()
    };
    let camera = Camera {
        view: [0.0, 0.0, 1.0, 1.0],
        pointer: None,
        rested: true,
    };
    let plan = planner::plan(
        &settings,
        &key,
        N,
        &Now {
            camera: &camera,
            wanted: &[Wanted {
                address: QuadAddress::root(),
                complexity: 0.0,
            }],
            cache: &QuadCache::default(),
            in_flight: &in_flight,
            failed: &|_| false,
        },
    );
    assert!(
        !plan.cancel.contains(&JobId(1)),
        "the job on the way, at landing 3, is cancelled"
    );
    assert!(
        plan.cancel.contains(&JobId(2)) && plan.cancel.contains(&JobId(3)),
        "a job past the playhead is kept: {:?}",
        plan.cancel
    );
    let asked: Vec<Option<u32>> = plan.submit.iter().map(Request::landing).collect();
    assert_eq!(
        asked,
        [Some(playhead)],
        "the quad is not asked for at the playhead's landing"
    );
}

#[test]
fn landing_a_job_on_the_way_is_kept() {
    check_on_the_way(5);
}

validation::negative_control!(
    landing_a_job_on_the_way_is_kept,
    "the playhead behind the job",
    expected = "the job on the way, at landing 3, is cancelled",
    check_on_the_way(2)
);
