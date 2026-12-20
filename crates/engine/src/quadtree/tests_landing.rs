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
//! - **A march kept between landings is the march from 0 at each.** An 8 × 8 quad of a plane where samples collide,
//!   escape (their label re-read at each window mark) and stay bound, horizon 4 (32 landings of `Δ_sync = 1/8`), copies 0
//!   and 2: a kept march asked for every landing 0 to 32 in turn, then the horizon (`None`), and another asked for
//!   landings 2, 3, 9, 10 and 21 (playback's skips) then the horizon, give at each the records [`Cpu`] marches from
//!   `t = 0` to it, every sample's outcome, `SimState` words, word and descriptor bit for bit, and the same read-side
//!   values. The sample set must hold a collision, an escape, a sample still bounded at the top and a sample whose label
//!   changes from one landing to the next; decode failures and exhausted budgets are counted and reported. Control: the
//!   kept march with each sample's carried regularised state dropped before every landing but its first, so it goes on
//!   from its stored record alone, differs.
//! - **The threaded source goes on from the last landing.** The root 4 × 4 quad of the start plane at horizon 2, asked
//!   for at landings 1 to 6 in turn through the threaded march, delivers at each [`Cpu`]'s records from 0 byte for byte,
//!   and every job after the first goes on from the last ([`QuadSource::marched`]: one job continued, one landing
//!   marched). Control: the source with no march kept marches each landing from 0 (landing 2 counts 2 landings).
//! - **A scrub back begins the kept march again.** The same quad at landing 6, then landing 2: landing 2's records from
//!   a march begun again from 0 (one march from 0, two landings, one march kept, holding bytes), and a keep of no quad
//!   drops it. Controls: the source with no march kept (none kept); the source ignoring a keep (still one kept).
//! - **A kept march that panics as it is made is an error.** Through one worker, a backend whose first kept march
//!   panics as it is made: that job is delivered within 30 s as an error carrying the panic's message, no march is
//!   held, and a job after it delivers [`Cpu`]'s records at its landing. Control: the kept march's calls unguarded,
//!   so the panic unwinds out of the worker and the job is never delivered.
//! - **A job on the way is kept, one past the playhead dropped.** With the playhead's landing at 5 and the root quad
//!   wanted, a job of that quad at landing 3 is kept, one at landing 9 and one at the horizon are cancelled; with no job
//!   on the way it is asked for
//!   at landing 5. Control: the same jobs with the playhead at landing 2 cancel the job at 3.
//! - **The quad waits for the job on the way.** The playhead at landing 5, the root quad wanted, one job of it in flight
//!   at landing 3: the plan submits nothing. Control: the job in flight of another sim key's quad is not on the way,
//!   and the quad is asked for.

use std::sync::Arc;

use super::cache::{QuadCache, QuadKey, Source};
use super::march::{Stepped, Threaded};
use super::planner::{self, Camera, JobId, Now, QuadSource, Request, Settings, Wanted};
use super::{playhead_landing, Quad, QuadAddress};
use crate::contract::sim_config::{Horizon, SimConfig, Window};
use crate::field::record::NoTap;
use crate::field::{Cancel, Cpu, CpuKept, FieldBackend, Kept, Marcher, Outcome, Stored};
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

/// The payload bytes of the body `source` delivers for `request`.
fn bytes_of(source: &mut dyn QuadSource, request: &Request) -> Vec<u8> {
    let job = source.submit(request);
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

fn check_goes_on(source: &mut dyn QuadSource) {
    let key = sim(2.0);
    let quad = Quad::root(N);
    let from_zero = |k: u32| {
        let b = at(&quad.sim(&key), Some(k)).bytes();
        [b.simstate, b.word, b.ic].concat()
    };
    for k in 1..=6 {
        let got = bytes_of(source, &request(&key, Some(k)));
        assert!(
            got == from_zero(k),
            "landing {k}'s records are not the march from 0's"
        );
        let count = source.marched();
        if k > 1 {
            assert_eq!(
                (count.continued, count.landings),
                (1, 1),
                "the job at landing {k} did not go on one landing from the last: {count:?}"
            );
        }
    }
}

#[test]
fn landing_the_threaded_source_goes_on_from_the_last_landing() {
    check_goes_on(&mut Threaded::with_workers(Arc::new(Cpu), 1));
}

/// Landing 6 then a scrub back to landing 2 through `source`: landing 2's records from a march begun again from 0
/// and kept; then a keep of no quad drops it.
fn check_scrub_back(source: &mut dyn QuadSource) {
    let key = sim(2.0);
    let quad = Quad::root(N);
    bytes_of(source, &request(&key, Some(6)));
    source.marched();
    let b = at(&quad.sim(&key), Some(2)).bytes();
    assert!(
        bytes_of(source, &request(&key, Some(2))) == [b.simstate, b.word, b.ic].concat(),
        "the scrub back's records are not landing 2's from 0"
    );
    let count = source.marched();
    assert_eq!(
        (count.from_zero, count.landings, count.kept),
        (1, 2, 1),
        "the scrub back did not march afresh from 0: {count:?}"
    );
    assert!(count.kept_bytes > 0, "the kept march holds no bytes");
    source.keep(&[]);
    assert_eq!(
        source.marched().kept,
        0,
        "a keep of no quad left the march kept"
    );
}

#[test]
fn landing_a_scrub_back_begins_the_kept_march_again() {
    check_scrub_back(&mut Threaded::with_workers(Arc::new(Cpu), 1));
}

#[cfg(feature = "controls")]
mod landing_scrub_back {
    use super::*;
    validation::negative_control!(
        landing_a_scrub_back_begins_the_kept_march_again,
        "the source with no march kept",
        expected = "the scrub back did not march afresh from 0",
        check_scrub_back(&mut Threaded::faulty(
            Arc::new(Cpu),
            1,
            crate::quadtree::march::Fault::NoKeep
        ))
    );
}

#[cfg(feature = "controls")]
mod landing_scrub_back_ignoring_keep {
    use super::*;
    validation::negative_control!(
        landing_a_scrub_back_begins_the_kept_march_again,
        "the source ignoring a keep",
        expected = "a keep of no quad left the march kept",
        check_scrub_back(&mut Threaded::faulty(
            Arc::new(Cpu),
            1,
            crate::quadtree::march::Fault::IgnoreKeep
        ))
    );
}

#[cfg(feature = "controls")]
mod landing_no_keep {
    use super::*;
    validation::negative_control!(
        landing_the_threaded_source_goes_on_from_the_last_landing,
        "the source with no march kept",
        expected = "did not go on one landing from the last",
        check_goes_on(&mut Threaded::faulty(
            Arc::new(Cpu),
            1,
            crate::quadtree::march::Fault::NoKeep
        ))
    );
}

/// [`Cpu`], whose first kept march panics as it is made: a device lost while it allocates the survey.
#[derive(Default)]
struct PanicsKeeping {
    panicked: std::sync::atomic::AtomicBool,
}

impl FieldBackend for PanicsKeeping {
    fn field(
        &self,
        sim: &SimConfig,
        size: [usize; 2],
    ) -> Result<crate::field::Field, crate::field::FieldError> {
        Cpu.field(sim, size)
    }

    fn stored_at(
        &self,
        sim: &SimConfig,
        size: [usize; 2],
        copy: u32,
        landing: Option<u32>,
        cancel: &Cancel,
    ) -> Result<Option<Stored>, crate::field::FieldError> {
        Cpu.stored_at(sim, size, copy, landing, cancel)
    }

    fn kept(
        &self,
        sim: &SimConfig,
        size: [usize; 2],
        copy: u32,
    ) -> Option<Result<Box<dyn Kept>, crate::field::FieldError>> {
        if !self
            .panicked
            .swap(true, std::sync::atomic::Ordering::SeqCst)
        {
            panic!("the device was lost making the kept march");
        }
        Cpu.kept(sim, size, copy)
    }
}

/// A job whose kept march panics as it is made is delivered as an error, and the next job (the one worker's) marches.
fn check_kept_panic(source: &mut dyn QuadSource) {
    let key = sim(2.0);
    let job = source.submit(&request(&key, Some(1)));
    let end = std::time::Instant::now() + std::time::Duration::from_secs(30);
    let delivered = loop {
        if let Some(d) = source.poll(1).into_iter().find(|d| d.job == job) {
            break d;
        }
        assert!(
            std::time::Instant::now() < end,
            "the job whose kept march panicked was never delivered"
        );
        std::thread::sleep(std::time::Duration::from_millis(1));
    };
    let why = delivered
        .result
        .expect_err("the panicking job delivered a body");
    assert!(
        why.contains("the device was lost"),
        "the job's error: {why}"
    );
    assert_eq!(
        source.marched().kept,
        0,
        "the panicked march's slot is still held"
    );
    let b = at(&Quad::root(N).sim(&key), Some(2)).bytes();
    assert!(
        bytes_of(source, &request(&key, Some(2))) == [b.simstate, b.word, b.ic].concat(),
        "the job after the panic did not march landing 2"
    );
}

#[test]
fn landing_a_kept_march_that_panics_as_it_is_made_is_an_error() {
    check_kept_panic(&mut Threaded::with_workers(
        Arc::new(PanicsKeeping::default()),
        1,
    ));
}

#[cfg(feature = "controls")]
mod landing_kept_unguarded {
    use super::*;
    validation::negative_control!(
        landing_a_kept_march_that_panics_as_it_is_made_is_an_error,
        "the kept march's calls unguarded",
        expected = "was never delivered",
        check_kept_panic(&mut Threaded::faulty(
            Arc::new(PanicsKeeping::default()),
            1,
            crate::quadtree::march::Fault::Unguarded
        ))
    );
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
/// which are kept, that the quad waits for the job on the way, and that it is asked for at the playhead's landing once
/// none is.
fn check_on_the_way(playhead: u32) {
    let key = sim(2.0);
    let quad = Quad::root(N);
    let at = |landing| QuadKey::from(&key, &quad, Source::cpu()).at_landing(landing);
    let in_flight = [
        (JobId(1), at(Some(3))),
        (JobId(2), at(Some(9))),
        (JobId(3), at(None)),
    ];
    let plan_with = |in_flight: &[(JobId, QuadKey)]| {
        let settings = Settings {
            landing: Some(playhead),
            ..Settings::default()
        };
        let camera = Camera {
            view: [0.0, 0.0, 1.0, 1.0],
            pointer: None,
            rested: true,
        };
        planner::plan(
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
                in_flight,
                failed: &|_| false,
            },
        )
    };
    let plan = plan_with(&in_flight);
    assert!(
        !plan.cancel.contains(&JobId(1)),
        "the job on the way, at landing 3, is cancelled"
    );
    assert!(
        plan.cancel.contains(&JobId(2)) && plan.cancel.contains(&JobId(3)),
        "a job past the playhead is kept: {:?}",
        plan.cancel
    );
    let asked: Vec<Option<u32>> = plan_with(&in_flight[1..])
        .submit
        .iter()
        .map(Request::landing)
        .collect();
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

/// The plan with the playhead at landing 5, the root quad wanted and one job in flight, at landing 3 of `job_key`'s
/// root quad: nothing is submitted, as the quad waits for the job on the way (its march is the one landing 5 goes on
/// from).
fn check_waits(job_key: &SimConfig) {
    let key = sim(2.0);
    let quad = Quad::root(N);
    let settings = Settings {
        landing: Some(5),
        ..Settings::default()
    };
    let camera = Camera {
        view: [0.0, 0.0, 1.0, 1.0],
        pointer: None,
        rested: true,
    };
    let in_flight = [(
        JobId(1),
        QuadKey::from(job_key, &quad, Source::cpu()).at_landing(Some(3)),
    )];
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
        plan.submit.is_empty(),
        "the quad is asked for beside the job on the way: {:?}",
        plan.submit.iter().map(Request::landing).collect::<Vec<_>>()
    );
}

#[test]
fn landing_the_quad_waits_for_the_job_on_the_way() {
    check_waits(&sim(2.0));
}

validation::negative_control!(
    landing_the_quad_waits_for_the_job_on_the_way,
    "the job in flight another sim key's quad, so not on the way",
    expected = "the quad is asked for beside the job on the way",
    check_waits(&sim(3.0))
);

validation::negative_control!(
    landing_a_job_on_the_way_is_kept,
    "the playhead behind the job",
    expected = "the job on the way, at landing 3, is cancelled",
    check_on_the_way(2)
);

// --- a march kept between landings ---------------------------------------------------------------------------------

/// The kept march's quad: 8 × 8.
const KEPT_N: usize = 8;

/// A plane where samples collide, escape and stay bound by a horizon of 4: the GPU source's tests' plane.
pub(crate) fn kept_view() -> SimConfig {
    let e = |k: usize| core::array::from_fn(|i| if i == k { 1.0f32 } else { 0.0 });
    let quad = SliceQuad {
        chart: Latent {
            z0: [0.180, 0.410, 0.0, -0.227, 0.0, 0.312, 0.333, 0.333].map(|x: f64| x as f32),
            q1: e(0),
            q2: e(1),
        },
        window: Window::SQUARE,
        size: [1, 1],
    };
    SimConfig {
        horizon: Horizon::at(4.0),
        ..quad.sim_key()
    }
}

/// What the landings of a kept march held, over every landing and sample.
#[derive(Debug, Default)]
pub(crate) struct Census {
    /// Samples at a landing that read collision, escape, bounded, decode failure; budgets exhausted.
    pub collision: usize,
    pub escape: usize,
    pub bounded: usize,
    pub decode_failed: usize,
    pub exhausted: usize,
    /// A sample's state differing from its state one landing before.
    pub changed: usize,
}

/// What makes a kept march: of the sim key, its quad's size and the copy.
pub(crate) type MakeKept = dyn Fn(&SimConfig, [usize; 2], u32) -> Box<dyn Kept>;

/// Asks kept marches made by `make` (of `sim`, its quad `KEPT_N` square, the copy) for every landing in turn and for
/// playback's skips, each against `reference`'s march from 0 to the landing: every sample bit for bit.
pub(crate) fn check_kept(make: &MakeKept, reference: &dyn FieldBackend) -> Census {
    use kernel::payload::{
        bb_budget_exhausted, STATE_BOUNDED, STATE_COLLISION, STATE_DECODE_FAILED, STATE_ESCAPE,
    };
    let sim = kept_view();
    let size = [KEPT_N; 2];
    let mut census = Census::default();
    for copy in [0, 2] {
        let mut every = make(&sim, size, copy);
        let top = every.top();
        assert_eq!(top, 32, "the horizon is not 32 landings");
        let walks: [Vec<Option<u32>>; 2] = [
            (0..=top).map(Some).chain([None]).collect(),
            [2, 3, 9, 10, 21]
                .map(Some)
                .into_iter()
                .chain([None])
                .collect(),
        ];
        for (w, walk) in walks.iter().enumerate() {
            let mut kept = if w == 0 {
                std::mem::replace(&mut every, make(&sim, size, copy))
            } else {
                make(&sim, size, copy)
            };
            let mut before: Option<Vec<u32>> = None;
            for &landing in walk {
                let got = kept
                    .to(landing, &Cancel::new())
                    .expect("the kept march's landing")
                    .expect("a landing nothing cancelled");
                let want = reference
                    .stored_at(&sim, size, copy, landing, &Cancel::new())
                    .expect("the march from 0")
                    .expect("a march nothing cancelled");
                let differ = (0..KEPT_N * KEPT_N)
                    .filter(|&i| {
                        got.field.outcomes[i] != want.field.outcomes[i]
                            || got.records[i] != want.records[i]
                    })
                    .count();
                if differ != 0 {
                    println!(
                        "copy {copy}, walk {w}, landing {landing:?}: {differ} of {} samples differ",
                        KEPT_N * KEPT_N
                    );
                }
                assert_eq!(
                    differ, 0,
                    "the kept march at landing {landing:?} differs from the march from 0"
                );
                assert_eq!(
                    got.read, want.read,
                    "the read-side values differ at {landing:?}"
                );
                let states: Vec<u32> = got.field.outcomes.iter().map(|o| o.state).collect();
                if w == 0 {
                    for (i, s) in states.iter().enumerate() {
                        census.collision += usize::from(*s == STATE_COLLISION);
                        census.escape += usize::from(*s == STATE_ESCAPE);
                        census.bounded += usize::from(*s == STATE_BOUNDED);
                        census.decode_failed += usize::from(*s == STATE_DECODE_FAILED);
                        census.exhausted +=
                            usize::from(bb_budget_exhausted(got.records[i].sim.budget_bits));
                    }
                    if let Some(b) = &before {
                        census.changed += states.iter().zip(b).filter(|(x, y)| x != y).count();
                    }
                    before = Some(states);
                }
            }
        }
    }
    println!("{census:?}");
    assert!(
        census.collision > 0 && census.escape > 0 && census.bounded > 0 && census.changed > 0,
        "the sample set lacks a collision, an escape, a bounded sample or a changing label: the check is vacuous"
    );
    census
}

#[test]
fn a_kept_march_is_the_march_from_zero_at_every_landing() {
    check_kept(
        &|sim, size, copy| Box::new(CpuKept::new(sim, size, copy).expect("the kept march")),
        &Cpu,
    );
}

#[cfg(feature = "controls")]
mod kept_forgets_carried {
    use super::*;
    use crate::field::kept::Fault;
    validation::negative_control!(
        a_kept_march_is_the_march_from_zero_at_every_landing,
        "the kept march going on from each sample's stored record, its carried state dropped",
        expected = "differs from the march from 0",
        {
            check_kept(
                &|sim, size, copy| {
                    Box::new(
                        CpuKept::faulty(sim, size, copy, Fault::ForgetCarried)
                            .expect("the kept march"),
                    )
                },
                &Cpu,
            );
        }
    );
}
