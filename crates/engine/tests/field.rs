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

// ----- the free-fall plane: the live field decoding the third-body chart -----
//
// **Criteria, written before the first run.**
// - `free_fall_start_collisions`: at equal masses, the pixel `(−½, 0)` (body 2 on body 0) and the pixel `(+½, 0)` (body 2
//   on body 1) are each labelled `collision` by the field's dispatch-time pass, at pairs 1 and 0, the pairs opposite
//   the bodies not in them (`kernel/tests/collision.rs`); the pixel `(−½ + 10⁻², 0)` is not a start collision.
// - `free_fall_decodes_finite`: every sample of a 32 × 32 field over `[−1.5, 1.5]²` decodes to a finite IC, undegenerate.
// - `free_fall_ring`: the ring is the radius past which bodies 0 and 1 start within `r_coll`. At I = 1 their
//   separation is `1/ℓ` with `ℓ² = μ_ρ + μ_λ|w|²`, so the ring is `|w|_ring = √((1/r_coll² − μ_ρ)/μ_λ)` from the key's
//   own `r_coll²`; the pixel at `1.01·|w|_ring` is pair 2's collision at `t = 0` and the field's outcome, the pixel at
//   `0.99·|w|_ring` is not a start collision (the field's own march runs it), and the radius where the label flips, found by bisection on the field's
//   own decode and pass, is `|w|_ring` within 10⁻⁴ relative (f32 positions of separation 10⁻³ carry 6·10⁻⁵; measured 4·10⁻⁵ at most).
//   Controls: the inside pixel asserted a start collision fails.

use engine::contract::sim_config::{ChartId, SimConfig};
use engine::field::Marcher;
use kernel::detect::t0::t0;

/// The free-fall plane of the mass ratio `m`, one sample at `(ξ, η) = at`, horizon 13.
fn free_fall(m: [f64; 3], at: [f64; 2]) -> SimConfig {
    let mut sim = sim_at(13.0);
    sim.chart.id = ChartId::third_body(m).expect("positive masses");
    sim.chart.window = Window {
        centre: at,
        half: [0.0; 2],
    };
    sim
}

/// The dispatch-time label of the single sample of `sim`, as the field's pass gives it.
fn start_label(sim: &SimConfig) -> kernel::detect::t0::T0 {
    let marcher = Marcher::new(sim, [1, 1], false).expect("the march");
    let out = marcher.decoded(0).expect("the decode");
    let ic = engine::first_slice::narrow(&out.ic);
    t0(&ic, out.degenerate, &radius())
}

fn is_start_collision(sim: &SimConfig, pair: u32) -> bool {
    let l = start_label(sim);
    l.state == STATE_COLLISION && l.detail == pair
}

/// Whether the field's own march settled the single sample at dispatch, with no march (`Marcher::carrying` gives no
/// carried buffer), and the outcome it reported.
fn settled_at_dispatch(sim: &SimConfig) -> (bool, Outcome) {
    let marcher = Marcher::new(sim, [1, 1], false).expect("the march");
    let (outcome, _, end) = marcher.carrying(0, 0).expect("a sample");
    (end.is_none(), outcome)
}

fn check_start_collision(sim: &SimConfig, pair: u32) {
    assert!(
        is_start_collision(sim, pair),
        "the pixel is not a pair {pair} collision at t = 0: {:?}",
        start_label(sim)
    );
}

#[test]
fn free_fall_start_collisions() {
    let eq = [1.0; 3];
    check_start_collision(&free_fall(eq, [-0.5, 0.0]), 1);
    check_start_collision(&free_fall(eq, [0.5, 0.0]), 0);
    // The field reports it as its outcome, with no march.
    let marcher = Marcher::new(&free_fall(eq, [-0.5, 0.0]), [1, 1], false).expect("the march");
    assert_eq!(
        marcher.sample(0).expect("a sample").0,
        Outcome {
            state: STATE_COLLISION,
            detail: 1
        }
    );
    assert!(
        !is_start_collision(&free_fall(eq, [-0.49, 0.0]), 1),
        "a pixel 10⁻² from the collision is a start collision"
    );
}

negative_control!(
    free_fall_start_collisions,
    "a pixel 10⁻² from the 0–2 collision asserted a start collision",
    expected = "the pixel is not a pair 1 collision at t = 0",
    check_start_collision(&free_fall([1.0; 3], [-0.49, 0.0]), 1)
);

fn check_finite(ic: &Ic<f64>) {
    let all =
        ic.m.iter()
            .chain(ic.r.iter().flatten())
            .chain(ic.p.iter().flatten());
    assert!(
        all.into_iter().all(|x| x.is_finite()),
        "a non-finite decode"
    );
}

#[test]
fn free_fall_decodes_finite() {
    for m in [[1.0; 3], [3.0, 4.0, 5.0]] {
        let mut sim = free_fall(m, [0.0, 0.0]);
        sim.chart.window.half = [1.5, 1.5];
        let marcher = Marcher::new(&sim, [32, 32], false).expect("the march");
        for i in 0..marcher.len() {
            let out = marcher.decoded(i).expect("the decode");
            check_finite(&out.ic);
            assert!(out.degenerate.is_none(), "sample {i} is degenerate");
        }
    }
}

negative_control!(
    free_fall_decodes_finite,
    "a decode with a NaN position",
    expected = "a non-finite decode",
    {
        let mut ic = Marcher::new(&free_fall([1.0; 3], [0.1, 0.2]), [1, 1], false)
            .expect("the march")
            .decoded(0)
            .expect("the decode")
            .ic;
        ic.r[1][0] = f64::NAN;
        check_finite(&ic);
    }
);

/// The `|w|` at which bodies 0 and 1 start `r_coll` apart under the masses `m` (a ratio): the module's note.
fn ring_radius(m: [f64; 3]) -> f64 {
    let t = m[0] + m[1] + m[2];
    let [m0, m1, m2] = m.map(|x| x / t);
    let (mu_rho, mu_lambda) = (m0 * m1 / (m0 + m1), m2 * (m0 + m1));
    let r2 = f64::from(radius().squared());
    ((1.0 / r2 - mu_rho) / mu_lambda).sqrt()
}

/// The pixel at distance `w` along `v = 0` from the inner pair's centre of mass, which sits `δ` along `ξ`.
fn at_w(m: [f64; 3], w: f64) -> [f64; 2] {
    let delta = (m[1] - m[0]) / (2.0 * (m[0] + m[1]));
    [delta + w, 0.0]
}

fn check_ring(m: [f64; 3], inside: bool) {
    let ring = ring_radius(m);
    let factor = if inside { 0.99 } else { 1.01 };
    let sim = free_fall(m, at_w(m, factor * ring));
    check_start_collision(&sim, 2);
    // The field's own march reports it from the dispatch-time pass: settled before a step, as pair 2's collision.
    let (settled, outcome) = settled_at_dispatch(&sim);
    assert!(
        settled && outcome == PAIR_2,
        "the pixel is not a pair 2 collision at t = 0 in the field: settled {settled}, {outcome:?}"
    );
}

#[test]
fn free_fall_ring() {
    for m in [[1.0; 3], [3.0, 4.0, 5.0]] {
        let ring = ring_radius(m);
        check_ring(m, false);
        let inside = free_fall(m, at_w(m, 0.99 * ring));
        assert!(
            !is_start_collision(&inside, 2),
            "a pixel inside the ring is a start collision at {m:?}"
        );
        assert!(
            !settled_at_dispatch(&inside).0,
            "a pixel inside the ring is settled with no march at {m:?}"
        );
        // The measured ring: the flip of the field's own label, between half and twice the closed form.
        let (mut lo, mut hi) = (0.5 * ring, 2.0 * ring);
        for _ in 0..60 {
            let mid = 0.5 * (lo + hi);
            match is_start_collision(&free_fall(m, at_w(m, mid)), 2) {
                true => hi = mid,
                false => lo = mid,
            }
        }
        let measured = 0.5 * (lo + hi);
        println!("free_fall_ring {m:?}: closed form {ring:.4}, measured {measured:.4}");
        assert!(
            (measured - ring).abs() <= 1e-4 * ring,
            "the ring is at {measured}, not the closed form's {ring}"
        );
    }
}

negative_control!(
    free_fall_ring,
    "the pixel just inside the ring asserted a start collision",
    expected = "the pixel is not a pair 2 collision at t = 0",
    check_ring([1.0; 3], true)
);
