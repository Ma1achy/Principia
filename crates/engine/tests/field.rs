//! `engine::field`'s CPU backend: the march's labels on ICs whose ends are known (a head-on collision, the
//! figure-eight bounded) and the image's row order. A frame's histogram is gui's test (`real_field`).

use engine::contract::sim_config::Window;
use engine::dispatch::validate::DispatchError;
use engine::field::{heggie_params, outcome, Cpu, Field, FieldBackend, FieldError, Outcome};
use engine::first_slice::{uniforms, Quad};
use kernel::chart::Latent;
use kernel::decode::Ic;
use kernel::detect::collision::CollisionRadius;
use kernel::payload::{STATE_BOUNDED, STATE_COLLISION};
use render::colour::outcome::SWATCHES;
use validation::negative_control;

/// `state` at f32, as the field's records hold an IC.
fn ic32(m: [f64; 3], r: [[f64; 2]; 3], p: [[f64; 2]; 3]) -> Ic<f32> {
    Ic {
        m: m.map(|x| x as f32),
        r: r.map(|v| v.map(|x| x as f32)),
        p: p.map(|v| v.map(|x| x as f32)),
    }
}

/// The default collision threshold, `r_coll = 1e-3`, as the field reads it from the sim key.
fn radius() -> CollisionRadius {
    uniforms(50.0).expect("the default horizon").radius
}

/// The radial collision passage (validation's `radial`): bodies 0 and 1 fall head-on from rest and collide near
/// `t = 1.36`; marched to `t = 2` under `radius`, it must end `collision` of pair 2, the pair opposite body 2.
fn check_radial_collides(radius: CollisionRadius) {
    let f = validation::az::radial();
    let ic = ic32(f.state.m, f.state.r, f.state.p);
    let got = outcome(&ic, None, radius, f.boundaries, &heggie_params());
    assert_eq!(
        got,
        Outcome {
            state: STATE_COLLISION,
            detail: 2,
        },
        "the radial passage does not end in pair 2's collision"
    );
}

#[test]
fn radial_passage_is_a_collision() {
    check_radial_collides(radius());
}

negative_control!(
    radial_passage_is_a_collision,
    "with no collision threshold the passage runs through its collision to the horizon",
    expected = "does not end in pair 2's collision",
    check_radial_collides(CollisionRadius::none())
);

/// The figure-eight (validation's `figure_eight`), a bounded periodic orbit, marched to the default horizon with
/// `params`: it must end `bounded`.
fn check_figure_eight_bounded(params: engine::field::HgParams32) {
    let f = validation::drift::figure_eight();
    let ic = ic32(f.ic.m, f.ic.r, f.ic.p);
    let k = engine::field::boundaries(50.0, &params);
    let got = outcome(&ic, None, radius(), k, &params);
    assert_eq!(
        got,
        Outcome {
            state: STATE_BOUNDED,
            detail: 0,
        },
        "the figure-eight does not end bounded at the horizon"
    );
}

#[test]
fn figure_eight_is_bounded() {
    check_figure_eight_bounded(heggie_params());
}

negative_control!(
    figure_eight_is_bounded,
    "a step budget of ten steps leaves the march undetermined, `running`",
    expected = "does not end bounded",
    check_figure_eight_bounded(engine::field::HgParams32 {
        step_budget_rate: 0.0,
        n_min: 10,
        ..heggie_params()
    })
);

/// A 1 × 2 field, its bottom sample collision 1–2 (pair 2) and its top bounded: the image's first row must be the top
/// sample's swatch, the texture's rows running from the top.
fn check_image_rows(field: &Field) {
    let rgba = field.rgba8();
    let [r, g, b] = SWATCHES[0].srgb8;
    assert_eq!(
        &rgba[..4],
        &[r, g, b, 255],
        "the image's first row is not the field's top row"
    );
    let [r, g, b] = SWATCHES[1].srgb8;
    assert_eq!(
        &rgba[4..],
        &[r, g, b, 255],
        "the image's last row is not the field's bottom row"
    );
}

fn two_rows(bottom: Outcome, top: Outcome) -> Field {
    Field {
        size: [1, 2],
        outcomes: vec![bottom, top],
    }
}

const PAIR_2: Outcome = Outcome {
    state: STATE_COLLISION,
    detail: 2,
};
const BOUNDED: Outcome = Outcome {
    state: STATE_BOUNDED,
    detail: 0,
};

#[test]
fn image_rows_run_from_the_top() {
    check_image_rows(&two_rows(PAIR_2, BOUNDED));
}

negative_control!(
    image_rows_run_from_the_top,
    "the field's rows swapped, as an image written bottom-up would hold them",
    expected = "is not the field's top row",
    check_image_rows(&two_rows(BOUNDED, PAIR_2))
);

/// A field of one sample, `o`: it must have no colour, transparent, for the canvas to draw its background, and be in
/// no palette class, while the histogram keeps it under its own `(state, detail)`.
fn check_no_colour(o: Outcome) {
    let f = Field {
        size: [1, 1],
        outcomes: vec![o],
    };
    assert_eq!(f.histogram(), vec![(o, 1)]);
    assert_eq!(f.rgba8(), vec![0; 4], "the sample has a colour");
    assert_eq!(
        f.classes().iter().sum::<usize>(),
        0,
        "the sample is in a palette class"
    );
}

#[test]
fn a_decode_failure_is_transparent() {
    check_no_colour(Outcome {
        state: kernel::payload::STATE_DECODE_FAILED,
        detail: 1,
    });
}

negative_control!(
    a_decode_failure_is_transparent,
    "a bounded sample, which the palette draws in its black class",
    expected = "the sample has a colour",
    check_no_colour(BOUNDED)
);

/// The app's start view, "z_α × z_β" at the default base point, `q₁ = e_α`, `q₂ = e_β`, narrowed to f32.
fn start_view() -> Latent<f32> {
    let e = |k: usize| {
        let mut q = [0.0f32; 8];
        q[k] = 1.0;
        q
    };
    Latent {
        z0: [
            0.180,
            0.31757693755701344,
            0.0,
            -0.227,
            0.0,
            0.312,
            0.333,
            0.333,
        ]
        .map(|x: f64| x as f32),
        q1: e(0),
        q2: e(1),
    }
}

/// The start chart's sim key at horizon `t`, one sample across and up.
fn sim_at(t: f64) -> engine::contract::sim_config::SimConfig {
    let quad = Quad {
        chart: start_view(),
        window: Window::SQUARE,
        size: [1, 1],
    };
    let mut sim = quad.sim_key();
    sim.horizon.t = t;
    sim
}

/// Panics unless `run` returns, for each horizon, what the criterion says and never panics: 200 (the cap) gives a field
/// of its one sample; 200.5, 300 and 1e9 give `HorizonAboveCap`, shown as "horizon T · cap 200"; infinity gives
/// `HorizonNotFinite`; 0.1, below the escape window, gives `HorizonBelowWindow`.
fn check_refused_horizons(
    run: fn(&engine::contract::sim_config::SimConfig) -> Result<usize, FieldError>,
) {
    let ran = |t: f64| {
        std::panic::catch_unwind(|| run(&sim_at(t)))
            .unwrap_or_else(|_| panic!("the horizon {t} panicked instead of returning an error"))
    };
    assert_eq!(
        ran(200.0),
        Ok(1),
        "the cap itself is a horizon the engine runs"
    );
    for t in [200.5, 300.0, 1e9] {
        let err = ran(t).expect_err(&format!("the horizon {t} was not refused"));
        assert_eq!(
            err,
            FieldError::Dispatch(DispatchError::HorizonAboveCap { t_horizon: t }),
            "the horizon {t} was refused as something else"
        );
        assert_eq!(err.to_string(), format!("horizon {t} · cap 200"));
    }
    assert!(matches!(
        ran(f64::INFINITY),
        Err(FieldError::Dispatch(DispatchError::HorizonNotFinite { .. }))
    ));
    assert!(matches!(
        ran(0.1),
        Err(FieldError::Dispatch(
            DispatchError::HorizonBelowWindow { .. }
        ))
    ));
}

#[test]
fn a_horizon_over_the_cap_is_an_error_not_a_panic() {
    check_refused_horizons(|sim| Cpu.field(sim, [1, 1]).map(|f| f.outcomes.len()));
    check_refused_horizons(|sim| Cpu.stored(sim, [1, 1]).map(|s| s.records.len()));
}

negative_control!(
    a_horizon_over_the_cap_is_an_error_not_a_panic,
    "a backend that runs whatever horizon it is given refuses nothing",
    expected = "was not refused",
    check_refused_horizons(|sim| {
        let mut sim = sim.clone();
        sim.horizon.t = sim.horizon.t.min(200.0);
        Cpu.field(&sim, [1, 1]).map(|f| f.outcomes.len())
    })
);

/// Panics unless the stored step count's limit, 65535 sync boundaries, holds exactly: 65535 is held; 65536 is
/// `HorizonTooLong` with the horizon, the count and the limit it was asked at, shown as labels and values.
fn check_step_limit(check: fn(f64, u32) -> Result<(), FieldError>) {
    assert_eq!(check(8000.0, 65_535), Ok(()), "65535 steps is on the limit");
    let err = check(8000.1, 65_536).expect_err("65536 steps was not refused");
    assert_eq!(
        err,
        FieldError::HorizonTooLong {
            t_horizon: 8000.1,
            steps: 65_536,
            limit: 65_535
        }
    );
    assert_eq!(
        err.to_string(),
        "horizon 8000.1 · 65536 steps · limit 65535"
    );
}

#[test]
fn the_stored_step_count_limit_is_one_check() {
    check_step_limit(engine::field::error::check_horizon_steps);
}

negative_control!(
    the_stored_step_count_limit_is_one_check,
    "a check with the limit one too high refuses nothing at 65536",
    expected = "65536 steps was not refused",
    check_step_limit(|t, steps| engine::field::error::check_horizon_steps(
        t,
        steps.saturating_sub(1)
    ))
);

/// Panics unless `is_no_records` is true of a backend that keeps no records and false of a refused horizon and a
/// failed pool: no run's failure is read as the backend keeping no records.
fn check_no_records(is_no_records: fn(&FieldError) -> bool) {
    struct Bare;
    impl FieldBackend for Bare {
        fn field(
            &self,
            _: &engine::contract::sim_config::SimConfig,
            _: [usize; 2],
        ) -> Result<Field, FieldError> {
            Err(FieldError::Pool("x".into()))
        }
    }
    let sim = sim_at(50.0);
    let bare = Bare
        .stored(&sim, [1, 1])
        .expect_err("a bare backend kept records");
    assert!(
        is_no_records(&bare),
        "a backend with no records reads as {bare}"
    );
    let refused = Cpu
        .stored(&sim_at(300.0), [1, 1])
        .expect_err("300 was not refused");
    for failure in [refused, FieldError::Pool("x".into())] {
        assert!(
            !is_no_records(&failure),
            "{failure} looks like a backend with no records"
        );
    }
}

#[test]
fn a_backend_with_no_records_says_so() {
    check_no_records(FieldError::is_no_records);
}

negative_control!(
    a_backend_with_no_records_says_so,
    "a classifier that reads every error as no records answers a refused horizon by drawing the outcomes alone",
    expected = "looks like a backend with no records",
    check_no_records(|_| true)
);

// ── a refused occupant is an error too ────────────────────────────────────────────────────────────────────────

/// Four pairs, one of each regularisation, under RK4: the default among them.
fn pairs() -> [engine::contract::sim_config::Integrator; 4] {
    use engine::contract::sim_config::{Integrator, Regularisation, Stepper};
    [
        Regularisation::None,
        Regularisation::LogH,
        Regularisation::Heggie,
        Regularisation::AarsethZare,
    ]
    .map(|regularisation| Integrator {
        regularisation,
        stepper: Stepper::Rk4,
    })
}

/// Panics unless every pair, on the CPU field and its stored records, is refused at horizon `t` as the horizon
/// criterion says: `HorizonAboveCap`, whatever the pair, never a panic and never a march. `t = 300` is over the cap.
fn check_horizon_refused_under_every_pair(t: f64) {
    for integrator in pairs() {
        let mut sim = sim_at(t);
        sim.integrator = integrator;
        let ran = std::panic::catch_unwind(|| {
            (
                Cpu.field(&sim, [1, 1]).map(|f| f.size),
                Cpu.stored(&sim, [1, 1]).map(|s| s.read),
            )
        })
        .unwrap_or_else(|_| panic!("{integrator:?} at horizon {t} panicked"));
        for failure in [ran.0.err(), ran.1.err()] {
            assert_eq!(
                failure,
                Some(FieldError::Dispatch(DispatchError::HorizonAboveCap {
                    t_horizon: t
                })),
                "{integrator:?} at horizon {t} was not refused"
            );
        }
    }
}

#[test]
fn a_long_horizon_is_refused_under_every_occupant() {
    check_horizon_refused_under_every_pair(300.0);
}

negative_control!(
    a_long_horizon_is_refused_under_every_occupant,
    "a horizon inside the cap is not refused under any pair",
    expected = "was not refused",
    check_horizon_refused_under_every_pair(100.0)
);

/// Panics unless the refusal of the pair `integrator` is a `FieldError::Occupant` that shows as its pair and why,
/// "Aarseth–Zare × RK4 · no GPU variant", and is not read as a backend with no records.
fn check_occupant_refusal(integrator: engine::contract::sim_config::Integrator) {
    let refused = engine::field::occupant::OccupantRefused::NoGpuVariant { integrator };
    let err = FieldError::from(refused);
    assert_eq!(err, FieldError::Occupant(refused));
    assert_eq!(err.to_string(), "Aarseth–Zare × RK4 · no GPU variant");
    assert!(!err.is_no_records());
}

#[test]
fn a_refused_occupant_is_a_field_error_shown_by_its_pair() {
    check_occupant_refusal(pairs()[3]);
}

negative_control!(
    a_refused_occupant_is_a_field_error_shown_by_its_pair,
    "the default pair shown where Aarseth–Zare × RK4 is expected",
    expected = "Aarseth–Zare × RK4 · no GPU variant",
    check_occupant_refusal(pairs()[2])
);

/// Panics unless a field reads its window from the sim it is given and from nowhere else: over `whole`, a 2 × 1 field's
/// two samples sit at `(0.2, 0.4)` and `(0.4, 0.4)`, so their initial conditions are those of the 1 × 1 fields over the
/// windows centred there, `left` and `right`, each with its own sim.
fn check_window_is_the_sims(left: Window, right: Window) {
    let key = |window: Window| {
        let mut sim = sim_at(1.0);
        sim.chart.window = window;
        sim
    };
    let words = |window: Window, size: [usize; 2]| {
        Cpu.stored(&key(window), size)
            .expect("a stored field")
            .records
            .iter()
            .map(|r| engine::synthetic::ic_words(&r.ic))
            .collect::<Vec<_>>()
    };
    let whole = Window {
        centre: [0.3, 0.4],
        half: [0.2, 0.1],
    };
    let both = words(whole, [2, 1]);
    assert_eq!(
        both[0],
        words(left, [1, 1])[0],
        "the left sample is not where the sim's window puts it"
    );
    assert_eq!(
        both[1],
        words(right, [1, 1])[0],
        "the right sample is not where the sim's window puts it"
    );
}

#[test]
fn a_field_reads_the_sims_window() {
    let at = |u: f64| Window {
        centre: [u, 0.4],
        half: [0.1, 0.1],
    };
    check_window_is_the_sims(at(0.2), at(0.4));
}

negative_control!(
    a_field_reads_the_sims_window,
    "a right sample taken over the default window is not where the sim's window puts it",
    expected = "the right sample is not where the sim's window puts it",
    check_window_is_the_sims(
        Window {
            centre: [0.2, 0.4],
            half: [0.1, 0.1],
        },
        Window::SQUARE
    )
);

/// The GPU backend's tile, marched by the host's lanes (`engine::field::gpu`): the mapping, records, cancel and
/// progress around the dispatch, which need no device. The device's agreement is `flat_grid_gpu`'s.
mod gpu_backend {
    use std::sync::{Arc, Mutex};

    use engine::contract::sim_config::{Integrator, Regularisation, SimConfig, Stepper};
    use engine::field::gpu::{Batch, Gpu, Lanes, Marching};
    use engine::field::{Cancel, Stored};

    use super::*;

    /// The tile's side, two quads of 8.
    const N: usize = 16;

    /// The start view at horizon 1, short enough that the host lanes march a tile in seconds.
    fn sim() -> SimConfig {
        sim_at(1.0)
    }

    /// The marching `inner` seen by `see`, once a batch.
    struct Spy<M> {
        inner: M,
        see: Box<dyn Fn(&Batch<'_>) + Send + Sync>,
    }

    impl<M: Marching> Marching for Spy<M> {
        fn march(&self, batch: &Batch<'_>) -> Result<Vec<u32>, FieldError> {
            (self.see)(batch);
            self.inner.march(batch)
        }
    }

    /// The records of both backends at `(x, y)` of the CPU tile, the GPU's at `(gx, gy)`: panics unless the starting
    /// state, the march's end `(r, p)`, `E_0`, `Lz_0`, the outcome, the substep count and the descriptor are the CPU's
    /// bit for bit. The host lanes are the CPU's arithmetic, so any difference is the mapping's or the record's.
    fn check_same_records(cpu: &Stored, gpu: &Stored, transpose: bool) {
        for y in 0..N {
            for x in 0..N {
                let (gx, gy) = if transpose { (y, x) } else { (x, y) };
                let (c, g) = (cpu.record(x, y), gpu.record(gx, gy));
                assert_eq!(
                    cpu.field.at(x, y),
                    gpu.field.at(gx, gy),
                    "texel ({x}, {y}): the outcome is not the CPU tile's"
                );
                assert_eq!(
                    c.sim.r, g.sim.r,
                    "texel ({x}, {y}): r is not the CPU tile's"
                );
                assert_eq!(
                    c.sim.p, g.sim.p,
                    "texel ({x}, {y}): p is not the CPU tile's"
                );
                assert_eq!(
                    (c.sim.E_0, c.sim.Lz_0, c.sim.total_substeps),
                    (g.sim.E_0, g.sim.Lz_0, g.sim.total_substeps),
                    "texel ({x}, {y}): an invariant or the substep count is not the CPU tile's"
                );
                assert_eq!(
                    c.ic, g.ic,
                    "texel ({x}, {y}): the descriptor is not the CPU tile's"
                );
            }
        }
    }

    #[test]
    fn the_gpu_tile_is_the_cpu_tile_on_the_host_lanes() {
        let sim = sim();
        let cpu = Cpu.stored(&sim, [N, N]).expect("the CPU tile");
        let gpu = Gpu::new(Lanes).stored(&sim, [N, N]).expect("the GPU tile");
        check_same_records(&cpu, &gpu, false);
        // The records are on the survey's macro-step grid: the same physical horizon as the CPU's sync grid.
        let t = f64::from(gpu.read.dt_macro) * f64::from(gpu.read.horizon_steps);
        assert!(
            (t - 1.0).abs() < 1e-3,
            "the survey's grid ends at {t}, not the horizon 1"
        );
    }

    negative_control!(
        the_gpu_tile_is_the_cpu_tile_on_the_host_lanes,
        "the GPU tile read with its texel rows and columns swapped",
        expected = "is not the CPU tile's",
        {
            let sim = sim();
            let cpu = Cpu.stored(&sim, [N, N]).expect("the CPU tile");
            let gpu = Gpu::new(Lanes).stored(&sim, [N, N]).expect("the GPU tile");
            check_same_records(&cpu, &gpu, true);
        }
    );

    /// A size that is not a flat grid of quads is refused as a shape, never marched short.
    fn check_refused_shapes(sizes: &[[usize; 2]]) {
        for &size in sizes {
            let got = Gpu::new(Lanes).stored(&sim(), size);
            assert!(
                matches!(got, Err(FieldError::Shape(_))),
                "{size:?} is refused as a shape"
            );
        }
    }

    #[test]
    fn a_size_that_is_not_a_flat_grid_is_refused() {
        check_refused_shapes(&[[12, 12], [16, 8], [24, 24], [4, 4], [0, 0]]);
    }

    negative_control!(
        a_size_that_is_not_a_flat_grid_is_refused,
        "a size that is one",
        expected = "is refused as a shape",
        check_refused_shapes(&[[N, N]])
    );

    /// Whether the GPU backend refuses `rule` for a tile.
    fn refuses_rule(rule: engine::contract::sim_config::EscapeRule) -> bool {
        let mut sim = sim();
        sim.escape.rule = rule;
        matches!(
            Gpu::new(Lanes).stored(&sim, [N, N]),
            Err(FieldError::Pipeline(_))
        )
    }

    #[test]
    fn an_escape_rule_the_survey_does_not_run_is_refused() {
        use engine::contract::sim_config::EscapeRule;
        for rule in [
            EscapeRule::Closure,
            EscapeRule::EnergyFloor,
            EscapeRule::DistanceFloor,
            EscapeRule::Chazy,
        ] {
            assert!(refuses_rule(rule), "{rule:?} is refused on the GPU");
        }
    }

    negative_control!(
        an_escape_rule_the_survey_does_not_run_is_refused,
        "the default rule, which the GPU runs",
        expected = "is refused on the GPU",
        assert!(
            refuses_rule(engine::contract::sim_config::EscapeRule::default()),
            "the default rule is refused on the GPU"
        )
    );

    /// A marching that sets `cancel` after `rows` batches, and records the progress each batch began at.
    fn cancelling(
        cancel: &Cancel,
        rows: Option<usize>,
        began: &Arc<Mutex<Vec<u64>>>,
    ) -> Spy<Lanes> {
        let (cancel, began) = (cancel.clone(), Arc::clone(began));
        Spy {
            inner: Lanes,
            see: Box::new(move |_| {
                let mut began = began.lock().unwrap();
                began.push(cancel.progress().0);
                if Some(began.len()) == rows {
                    cancel.set();
                }
            }),
        }
    }

    /// A tile whose flag is set after `rows` rows (never, for `None`): whether it was delivered, the progress each row
    /// began at, and the progress at the end.
    fn run_cancelled(rows: Option<usize>) -> (bool, Vec<u64>, (u64, u64)) {
        let cancel = Cancel::new();
        cancel.expect((N * N) as u64);
        let began = Arc::new(Mutex::new(Vec::new()));
        let gpu = Gpu::new(cancelling(&cancel, rows, &began));
        let tile = gpu.stored_until(&sim(), [N, N], &cancel).expect("a result");
        let began = began.lock().unwrap().clone();
        (tile.is_some(), began, cancel.progress())
    }

    fn check_cancel_and_progress(cancel_after: Option<usize>) {
        let (delivered, began, progress) = run_cancelled(cancel_after);
        let per_row = (N * N / 2) as u64;
        match cancel_after {
            Some(rows) => {
                assert!(!delivered, "a cancelled job delivered a tile");
                assert_eq!(began.len(), rows, "the job went on marching after the flag");
                // The row in hand finishes (a submission cannot be interrupted) and is counted; the next never starts.
                assert_eq!(
                    progress.0,
                    per_row * rows as u64,
                    "progress counts the finished rows"
                );
            }
            None => {
                assert!(delivered, "a job nobody cancelled delivered no tile");
                assert_eq!(began, [0, per_row], "the progress each row began at");
                assert_eq!(
                    progress,
                    ((N * N) as u64, (N * N) as u64),
                    "the tile's progress at its end"
                );
            }
        }
    }

    #[test]
    fn a_cancelled_tile_delivers_nothing_and_progress_follows_the_rows() {
        check_cancel_and_progress(Some(1));
        check_cancel_and_progress(None);
    }

    negative_control!(
        a_cancelled_tile_delivers_nothing_and_progress_follows_the_rows,
        "a flag that is set after the first row, checked as if it never was",
        expected = "a job nobody cancelled delivered no tile",
        {
            // The first row's batch sets the flag: the same run, held to the criterion of an uncancelled one.
            let (delivered, ..) = run_cancelled(Some(1));
            assert!(delivered, "a job nobody cancelled delivered no tile");
        }
    );

    /// The pair `asked` marched for a sim key holding `held`: every batch the marching saw is `asked`.
    fn check_pair(held: Integrator, asked: Integrator) {
        let mut sim = sim();
        sim.integrator = held;
        let seen = Arc::new(Mutex::new(Vec::new()));
        let spy = {
            let seen = Arc::clone(&seen);
            Spy {
                inner: Lanes,
                see: Box::new(move |b: &Batch<'_>| seen.lock().unwrap().push(b.integrator)),
            }
        };
        Gpu::new(spy).stored(&sim, [N, N]).expect("a tile");
        let seen = seen.lock().unwrap();
        assert!(
            !seen.is_empty() && seen.iter().all(|i| *i == asked),
            "the pair marched is not the sim key's: {seen:?}"
        );
    }

    const NONE_RK4: Integrator = Integrator {
        regularisation: Regularisation::None,
        stepper: Stepper::Rk4,
    };

    #[test]
    fn the_sim_keys_pair_is_the_one_marched() {
        check_pair(NONE_RK4, NONE_RK4);
    }

    negative_control!(
        the_sim_keys_pair_is_the_one_marched,
        "a key held at none × RK4, asked for the default pair",
        expected = "the pair marched is not the sim key's",
        check_pair(NONE_RK4, Integrator::default())
    );
}
