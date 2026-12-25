//! `engine::prebake`: the uniform grid of quads, marched to one time and stitched.
//!
//! Pass criteria, written before the runs, with no tolerance:
//!
//! - `prebake_uniform`: on the zero view at horizon 1, 2 × 2 quads of 4 × 4 samples are the 8 × 8 field the backend
//!   gives in one piece: every outcome, every record and the read side's values, at landing 4 and at the horizon, by
//!   the CPU's field and by the GPU survey's lanes on the host. Control: one quad kept at its parent's sampling, as a
//!   quadtree leaf that stopped refining is.
//! - `prebake_keeps_the_window`: the same on a window a quarter of the square across, off its centre. Control: the
//!   prebake of the whole square.
//! - `prebake_asks_every_quad`: 4 × 4 quads over the window are each asked for once, all at one size, landing and copy,
//!   their windows equal in size and tiling the key's, whatever comes back, and the split threshold `tau` is in no key
//!   asked for. Control: the same requests less one quad, as an early out on a uniform quad would leave.
//! - `prebake_refuses`: a time past the horizon, before 0 or not a number, no samples, and a grid past `usize` are
//!   refused, and a cancelled prebake gives nothing. Control: a time inside the horizon, which is not refused.

use std::sync::Mutex;

use engine::contract::sim_config::{Horizon, SimConfig, Window};
use engine::field::{Cancel, Cpu, Field, FieldBackend, FieldError, Outcome, Record, Stored};
use engine::first_slice::Quad;
use engine::prebake::Prebake;
use engine::quadtree::gpu::{OnCpu, SurveyField};
use kernel::chart::Latent;
use validation::negative_control;

const T: f64 = 1.0;

fn zero_view(window: Window) -> SimConfig {
    let axis = |k: usize| core::array::from_fn(|i| if i == k { 1.0f32 } else { 0.0 });
    let quad = Quad {
        chart: Latent {
            z0: [0.0; 8],
            q1: axis(0),
            q2: axis(1),
        },
        window,
        size: [1, 1],
    };
    SimConfig {
        horizon: Horizon::at(T),
        ..quad.sim_key()
    }
}

fn off_centre() -> Window {
    Window {
        centre: [0.625, 0.25],
        half: [0.125, 0.125],
    }
}

fn baked(backend: &dyn FieldBackend, sim: &SimConfig, t: f64) -> Stored {
    Prebake::new(sim, 1, 4)
        .and_then(|p| p.at_time(t))
        .and_then(|p| p.run(backend, &Cancel::new()))
        .expect("the prebake")
        .expect("not cancelled")
}

fn whole(sim: &SimConfig, landing: Option<u32>) -> Stored {
    Cpu.stored_at(sim, [8, 8], 0, landing, &Cancel::new())
        .expect("the field")
        .expect("not cancelled")
}

fn check(got: &Stored, want: &Stored) {
    assert_eq!(got.field.size, want.field.size, "another grid");
    assert_eq!(got.read, want.read, "the read side's values differ");
    for (i, (a, b)) in got.records.iter().zip(&want.records).enumerate() {
        assert!(
            a == b && got.field.outcomes[i] == want.field.outcomes[i],
            "sample {i} is not the uniform field's"
        );
    }
}

/// The CPU's field with every sample of the quad right of the centre line's bottom half taken at half the sampling.
#[cfg(feature = "controls")]
struct OneCoarse;

#[cfg(feature = "controls")]
impl FieldBackend for OneCoarse {
    fn field(&self, sim: &SimConfig, size: [usize; 2]) -> Result<Field, FieldError> {
        Cpu.field(sim, size)
    }

    fn stored_at(
        &self,
        sim: &SimConfig,
        size: [usize; 2],
        copy: u32,
        landing: Option<u32>,
        cancel: &Cancel,
    ) -> Result<Option<Stored>, FieldError> {
        let fine = Cpu.stored_at(sim, size, copy, landing, cancel)?;
        if sim.chart.window.centre != [0.75, 0.25] {
            return Ok(fine);
        }
        let [w, h] = size;
        let coarse = Cpu.stored_at(sim, [w / 2, h / 2], copy, landing, cancel)?;
        Ok(fine.zip(coarse).map(|(mut fine, coarse)| {
            for i in 0..w * h {
                let at = (i / w / 2) * (w / 2) + i % w / 2;
                fine.field.outcomes[i] = coarse.field.outcomes[at];
                fine.records[i] = coarse.records[at];
            }
            fine
        }))
    }
}

#[test]
fn prebake_uniform() {
    let sim = zero_view(Window::SQUARE);
    for (t, landing) in [(0.5, Some(4)), (T, None)] {
        let want = whole(&sim, landing);
        check(&baked(&Cpu, &sim, t), &want);
        check(&baked(&SurveyField::new(OnCpu), &sim, t), &want);
    }
}

negative_control!(
    prebake_uniform,
    "one quad kept at its parent's sampling",
    expected = "is not the uniform field's",
    check(
        &baked(&OneCoarse, &zero_view(Window::SQUARE), T),
        &whole(&zero_view(Window::SQUARE), None)
    )
);

#[test]
fn prebake_keeps_the_window() {
    let sim = zero_view(off_centre());
    check(&baked(&Cpu, &sim, T), &whole(&sim, None));
}

negative_control!(
    prebake_keeps_the_window,
    "the whole square baked for a window inside it",
    expected = "is not the uniform field's",
    check(
        &baked(&Cpu, &zero_view(Window::SQUARE), T),
        &whole(&zero_view(off_centre()), None)
    )
);

/// What a backend was asked for.
#[derive(Clone, Debug)]
struct Asked {
    sim: SimConfig,
    size: [usize; 2],
    copy: u32,
    landing: Option<u32>,
}

/// Marches nothing: keeps what it was asked for, and answers every quad with one class.
#[derive(Default)]
struct Recorder(Mutex<Vec<Asked>>);

impl FieldBackend for Recorder {
    fn field(&self, _: &SimConfig, _: [usize; 2]) -> Result<Field, FieldError> {
        Err(FieldError::NoRecords)
    }

    fn stored_at(
        &self,
        sim: &SimConfig,
        size: [usize; 2],
        copy: u32,
        landing: Option<u32>,
        _: &Cancel,
    ) -> Result<Option<Stored>, FieldError> {
        self.0.lock().expect("the list").push(Asked {
            sim: sim.clone(),
            size,
            copy,
            landing,
        });
        let n = size[0] * size[1];
        Ok(Some(Stored {
            field: Field {
                size,
                outcomes: vec![Outcome::default(); n],
            },
            records: vec![Record::default(); n],
            read: engine::field::default_grid(8).read(),
            steps: None,
            echo: None,
        }))
    }
}

fn asked(tau: f64) -> Vec<Asked> {
    let mut sim = zero_view(off_centre());
    sim.quality.tau = tau;
    let recorder = Recorder::default();
    Prebake::new(&sim, 2, 8)
        .and_then(|p| p.at_time(0.5))
        .map(|p| p.at_copy(3))
        .and_then(|p| p.run(&recorder, &Cancel::new()))
        .expect("the prebake")
        .expect("not cancelled");
    recorder.0.into_inner().expect("the list")
}

fn check_asked(asked: &[Asked]) {
    let outer = off_centre();
    let mut corners: Vec<[i64; 2]> = asked
        .iter()
        .map(|a| {
            assert_eq!(
                (a.size, a.copy, a.landing),
                ([8, 8], 3, Some(4)),
                "a quad asked for at another size, copy or time"
            );
            let w = a.sim.chart.window;
            assert_eq!(
                w.half,
                outer.half.map(|h| h / 4.0),
                "a quad of another size"
            );
            [0, 1].map(|k| {
                let left = (w.centre[k] - w.half[k]) - (outer.centre[k] - outer.half[k]);
                (left / (2.0 * w.half[k])) as i64
            })
        })
        .collect();
    corners.sort_unstable();
    let every: Vec<[i64; 2]> = (0..4).flat_map(|x| (0..4).map(move |y| [x, y])).collect();
    assert_eq!(corners, every, "not every quad of the grid once");
}

#[test]
fn prebake_asks_every_quad() {
    let (a, b) = (asked(1e-6), asked(0.5));
    check_asked(&a);
    for (a, b) in a.iter().zip(&b) {
        assert_eq!(a.sim, b.sim, "the split threshold reached a quad's key");
    }
}

negative_control!(
    prebake_asks_every_quad,
    "one quad skipped",
    expected = "not every quad of the grid once",
    check_asked(&asked(0.5)[1..])
);

fn refused(t: f64) {
    let p = Prebake::new(&zero_view(Window::SQUARE), 1, 8).expect("a grid");
    assert!(p.at_time(t).is_err(), "t = {t} was not refused");
}

#[test]
fn prebake_refuses() {
    for t in [T + 1.0, -0.5, f64::NAN] {
        refused(t);
    }
    let sim = zero_view(Window::SQUARE);
    for (depth, n) in [(0, 0), (40, 8), (30, 1 << 20)] {
        assert!(Prebake::new(&sim, depth, n).is_err(), "2^{depth} × {n}");
    }
    let cancel = Cancel::new();
    cancel.set();
    let p = Prebake::new(&sim, 1, 8).expect("a grid");
    assert_eq!(p.run(&Cpu, &cancel).expect("no error"), None);
}

negative_control!(
    prebake_refuses,
    "a time inside the horizon",
    expected = "was not refused",
    refused(T / 2.0)
);
