//! `engine::field`'s CPU backend: the march's labels on ICs whose ends are known (a head-on collision, the
//! figure-eight bounded) and the image's row order. A frame's histogram is gui's test (`real_field`).

use engine::contract::sim_config::Window;
use engine::dispatch::validate::DispatchError;
use engine::field::record::NoTap;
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
    let got = outcome(&ic, None, radius, f.boundaries);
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

/// The figure-eight (validation's `figure_eight`), a bounded periodic orbit, marched to the default horizon by `march`:
/// it must end `bounded`.
fn check_figure_eight_bounded(march: fn(&Ic<f32>, u32) -> Outcome) {
    let f = validation::drift::figure_eight();
    let ic = ic32(f.ic.m, f.ic.r, f.ic.p);
    let k = engine::field::boundaries(50.0, &heggie_params());
    let got = march(&ic, k);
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
    check_figure_eight_bounded(|ic, k| outcome(ic, None, radius(), k));
}

/// Heggie's field values with a step budget of ten steps.
#[cfg(feature = "controls")]
struct TenSteps;

#[cfg(feature = "controls")]
impl kernel::regularisation::heggie::HgConfig for TenSteps {
    fn params<R: kernel::regularisation::az::AzReal>(
        delta_sync: R,
        eta: R,
    ) -> kernel::regularisation::heggie::HgParams<R> {
        use kernel::regularisation::heggie::{HgConfig, HgParams};
        HgParams {
            step_budget_rate: R::at_width(0.0, 0.0),
            n_min: 10,
            ..<engine::field::occupant::FieldValues as HgConfig>::params::<R>(delta_sync, eta)
        }
    }
}

negative_control!(
    figure_eight_is_bounded,
    "a step budget of ten steps leaves the march undetermined, `running`",
    expected = "does not end bounded",
    check_figure_eight_bounded(|ic, k| {
        engine::field::record::sample_under::<
            kernel::regularisation::Composed<
                kernel::occupant::rk4::Rk4,
                kernel::regularisation::heggie::Heggie<TenSteps>,
            >,
        >(
            engine::contract::sim_config::EscapeRule::default(),
            &engine::field::default_grid(k),
            ic,
            None,
            radius(),
            false,
            false,
        )
        .outcome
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

/// The named `L ≠ 0` outcome presets (`engine::outcome_presets`).
mod outcome_presets {
    use engine::contract::sim_config::{ChartId, SimConfig, Window};
    use engine::decode_dispatch::decode_held_with;
    use engine::field::{Marcher, Stored};
    use engine::outcome_presets::{provenance, Preset, PresetChart, Tally};
    use kernel::decode::Ic;
    use kernel::generated::links::Defaults;
    use kernel::payload::{STATE_COLLISION, STATE_DECODE_FAILED, STATE_ESCAPE, STATE_RUNNING};
    use validation::negative_control;

    /// `L_z` of `ic`, at f64.
    fn lz(ic: &Ic<f64>) -> f64 {
        (0..3)
            .map(|i| ic.r[i][0] * ic.p[i][1] - ic.r[i][1] * ic.p[i][0])
            .sum()
    }

    /// The kinetic energy of `ic`.
    fn kinetic(ic: &Ic<f64>) -> f64 {
        (0..3)
            .map(|i| (ic.p[i][0].powi(2) + ic.p[i][1].powi(2)) / (2.0 * ic.m[i]))
            .sum()
    }

    /// The potential of `ic`, `G = 1`.
    fn potential(ic: &Ic<f64>) -> f64 {
        [(0, 1), (0, 2), (1, 2)]
            .iter()
            .map(|&(i, j)| {
                let d = (ic.r[i][0] - ic.r[j][0]).hypot(ic.r[i][1] - ic.r[j][1]);
                -ic.m[i] * ic.m[j] / d
            })
            .sum()
    }

    /// The stored field of `sim` at `n × n`.
    fn stored(sim: &SimConfig, n: usize) -> Stored {
        engine::field::stored(sim, [n, n]).expect("a field")
    }

    /// What a preset is, value by value: the preset's constants are the measured ones, so moving one fires here.
    /// Criteria, written before the run: each field below equals the literal beside it exactly (all are exact at f32
    /// except `K_max`, which is `1/(3√3)` rounded to f32 and so is compared to `1e-7` relative).
    fn check_pins(lz_energy_k_max: f32, simplex_lz: f64) {
        let PresetChart::LzEnergy(le) = Preset::LzEnergy.chart() else {
            panic!("the (L_z, E) preset names another chart");
        };
        let i = le.0;
        assert_eq!(i.z_cfg, [0.0, 0.0], "the equilateral shape moved");
        assert_eq!(i.z_mass, [0.0, 0.0], "the equal masses moved");
        assert_eq!(i.gamma_k, 1.0, "the energy warp's exponent moved");
        let want = lz_energy_k_max;
        assert!(
            ((i.k_max - want) / want).abs() < 1e-7,
            "K_max moved off 1/(3√3): {}",
            i.k_max
        );
        assert_eq!(
            Preset::LzEnergy.lz_star(),
            None,
            "the (L_z, E) preset holds L_z"
        );
        let PresetChart::MassSimplex(ms) = Preset::RotatingSimplex.chart() else {
            panic!("the simplex preset names another chart");
        };
        assert_eq!((ms.nu0, ms.eps_m), (0.5, 1e-4), "the simplex's shape moved");
        assert_eq!(
            Preset::RotatingSimplex.lz_star(),
            Some(simplex_lz),
            "L* moved"
        );
        for p in Preset::ALL {
            let window = match p {
                Preset::FreeFall => Window {
                    centre: [0.0; 2],
                    half: [1.5; 2],
                },
                Preset::SuvakovPlane => engine::outcome_presets::suvakov_window(1.0),
                _ => Window::SQUARE,
            };
            assert_eq!(p.window(), window, "{} window moved", p.id());
            assert_eq!(p.sim().chart.window, window, "{} key window moved", p.id());
            assert_eq!(p.horizon(), 50.0, "{} horizon moved", p.id());
            assert!(p.stop_on_escape(), "{} no longer stops on escape", p.id());
            let sim = p.sim();
            assert_eq!(sim.horizon.t, 50.0);
            assert_eq!(sim.chart.lz_star, p.lz_star());
            assert!(sim.escape.stop_on_escape);
            assert_eq!(
                sim.escape.rule,
                engine::contract::sim_config::EscapeRule::Fewbody
            );
        }
        assert!(matches!(
            Preset::LzEnergy.sim().chart.id,
            ChartId::InvariantLe { .. }
        ));
        assert!(matches!(
            Preset::RotatingSimplex.sim().chart.id,
            ChartId::MassSimplex { .. }
        ));
        assert!(matches!(
            Preset::FreeFall.chart(),
            PresetChart::ThirdBody(_)
        ));
    }

    #[test]
    fn outcome_preset_constants_are_pinned() {
        check_pins(0.192_450_09, 0.25);
    }

    negative_control!(
        outcome_preset_constants_are_pinned,
        "a held L* moved from the preset's is not the preset's",
        expected = "L* moved",
        check_pins(0.192_450_09, 0.5)
    );

    // Pass criteria for the free-fall preset, written before the run.
    // - **The key names the chosen masses.** The preset opens at equal masses: its key's chart id is exactly
    //   `ChartId::third_body([1, 1, 1])`, its window is ±1.5 about the origin and it holds no `L_z`. For the ratio 3:4:5
    //   (`masses_edit`) the id is `ThirdBody { masses: [3/12, 4/12, 5/12] }` bit for bit, and `Preset::of` reads the key
    //   as the free-fall preset at any masses. Control: an id rebuilt from the held f32 chart (`SliceChart::id`),
    //   which normalises the widened f32 masses again, is not the key's.
    // - **One system is one key.** 3:4:5 and 6:8:10 give equal sim keys. Control: masses stored as typed.
    // - **The masses of a key that is not a system are refused.** A zero, negative, NaN or f32-subnormal mass makes no
    //   edit. Control: an accepted mass of 1e-60 (a ratio the f32 chart cannot hold).
    // - **The preset is a field.** Its key marches 8 × 8 samples with none failing to decode. Control: masses stored as
    //   typed are refused by the field.

    fn free_fall_key(ratio: [f64; 3], spelling: Spelling) -> SimConfig {
        use engine::contract::set_field::SimField;
        let base = Preset::FreeFall.sim();
        let SimField::Chart(chart) =
            engine::outcome_presets::masses_edit(&base, ratio).expect("a ratio of positive masses")
        else {
            panic!("the masses edit is not a chart edit");
        };
        let id = match spelling {
            Spelling::Key => chart.id,
            Spelling::AsTyped => ChartId::ThirdBody { masses: ratio },
            Spelling::HeldF32 => {
                use engine::first_slice::SliceChart;
                let ChartId::ThirdBody { masses } = chart.id else {
                    panic!("not the free-fall plane");
                };
                engine::field::chart::third_body(masses).id()
            }
        };
        SimConfig {
            chart: engine::contract::sim_config::Chart { id, ..chart },
            ..base
        }
    }

    /// How the key's masses are written: the key's own, or a spelling only a control uses.
    #[derive(Clone, Copy)]
    #[cfg_attr(not(feature = "controls"), allow(dead_code))]
    enum Spelling {
        Key,
        AsTyped,
        HeldF32,
    }

    fn check_free_fall_key(spelling: Spelling) {
        let open = Preset::FreeFall.sim();
        assert_eq!(
            open.chart.id,
            ChartId::third_body([1.0; 3]).expect("masses"),
            "the preset does not open at equal masses"
        );
        assert_eq!(open.chart.lz_star, None, "the free-fall plane holds an L_z");
        let key = free_fall_key([3.0, 4.0, 5.0], spelling);
        let want = ChartId::ThirdBody {
            masses: [3.0 / 12.0, 4.0 / 12.0, 5.0 / 12.0],
        };
        let (ChartId::ThirdBody { masses: got }, ChartId::ThirdBody { masses: want }) =
            (key.chart.id, want)
        else {
            panic!("the key is not the free-fall plane");
        };
        assert_eq!(
            got.map(f64::to_bits),
            want.map(f64::to_bits),
            "the key's masses are not the chosen 3:4:5"
        );
        assert_eq!(
            key.chart.window,
            Preset::FreeFall.window(),
            "the window moved"
        );
        assert_eq!(
            Preset::of(&key),
            Some(Preset::FreeFall),
            "the key is not read as the free-fall preset"
        );
    }

    #[test]
    fn the_free_fall_preset_names_the_chosen_masses() {
        check_free_fall_key(Spelling::Key);
    }

    negative_control!(
        the_free_fall_preset_names_the_chosen_masses,
        "the id rebuilt from the held f32 chart",
        expected = "the key's masses are not the chosen 3:4:5",
        check_free_fall_key(Spelling::HeldF32)
    );

    // Pass criteria for the Šuvakov-plane preset, written before the run.
    // - **The key names the chosen middle mass.** The preset opens at m₃ = 1 on `ChartId::SuvakovPlane { m3: 1 }`
    //   holding no `L_z`; the edit at 4 gives `SuvakovPlane { m3: 4 }` over the quadrant `[0, r(4)]²`, `r` the bound
    //   radius, `Preset::of` reads it as this preset and `suvakov_m3_of` returns 4 exactly. Control: the window left
    //   at the m₃ = 1 quadrant is not the mass's own.
    // - **A mass that is not a system is refused.** Zero, negative, NaN, infinite or f32-subnormal makes no edit.
    //   Control: an accepted 1e-60.

    fn check_suvakov_key(stale_window: bool) {
        use engine::contract::set_field::SimField;
        use engine::outcome_presets::{suvakov_edit, suvakov_m3_of, suvakov_window};
        let open = Preset::SuvakovPlane.sim();
        assert_eq!(
            open.chart.id,
            ChartId::suvakov_plane(1.0).expect("a mass"),
            "the preset does not open at m₃ = 1"
        );
        assert_eq!(open.chart.lz_star, None, "the Šuvakov plane holds an L_z");
        let SimField::Chart(chart) = suvakov_edit(&open, 4.0).expect("a positive mass") else {
            panic!("the edit is not a chart edit");
        };
        let key = SimConfig {
            chart: if stale_window {
                engine::contract::sim_config::Chart {
                    window: suvakov_window(1.0),
                    ..chart
                }
            } else {
                chart
            },
            ..open
        };
        assert_eq!(suvakov_m3_of(&key), Some(4.0), "the key's mass moved");
        assert_eq!(
            key.chart.window,
            suvakov_window(4.0),
            "the key's window is not the mass's own quadrant"
        );
        assert_eq!(
            Preset::of(&key),
            Some(Preset::SuvakovPlane),
            "the key is not read as the Šuvakov preset"
        );
        for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert!(suvakov_edit(&key, bad).is_none(), "{bad} made an edit");
        }
    }

    #[test]
    fn the_suvakov_preset_names_the_chosen_middle_mass() {
        check_suvakov_key(false);
    }

    negative_control!(
        the_suvakov_preset_names_the_chosen_middle_mass,
        "the window left at the equal-mass quadrant",
        expected = "the key's window is not the mass's own quadrant",
        check_suvakov_key(true)
    );

    #[test]
    fn the_suvakov_edit_refuses_a_mass_f32_cannot_hold() {
        let open = Preset::SuvakovPlane.sim();
        assert!(engine::outcome_presets::suvakov_edit(&open, 1e-60).is_none());
    }

    negative_control!(
        the_suvakov_edit_refuses_a_mass_f32_cannot_hold,
        "an accepted 1e-60 is the failure",
        expected = "assertion",
        assert!(engine::outcome_presets::suvakov_edit(&Preset::SuvakovPlane.sim(), 1.0).is_none())
    );

    // A key read straight from a saved file skips the editor's guard, so the field refuses a middle mass the held f32
    // chart cannot hold: 1e-50 is positive and finite at f64 and rounds to zero at f32. Control: a mass f32 holds.
    fn check_suvakov_key_read_directly(m3: f64) {
        let mut sim = Preset::SuvakovPlane.sim();
        sim.chart.id = ChartId::SuvakovPlane { m3 };
        let refused = engine::field::stored(&sim, [4, 4]).is_err();
        assert!(refused, "the field accepted the middle mass {m3:e}");
    }

    #[test]
    fn a_saved_suvakov_key_with_an_f32_zero_mass_is_refused() {
        check_suvakov_key_read_directly(1e-50);
    }

    negative_control!(
        a_saved_suvakov_key_with_an_f32_zero_mass_is_refused,
        "a mass f32 holds is not refused",
        expected = "the field accepted the middle mass",
        check_suvakov_key_read_directly(2.0)
    );

    fn check_one_key(spelling: Spelling) {
        assert_eq!(
            free_fall_key([3.0, 4.0, 5.0], spelling),
            free_fall_key([6.0, 8.0, 10.0], spelling),
            "two spellings of one system are two keys"
        );
    }

    #[test]
    fn the_free_fall_masses_ratio_is_one_key() {
        check_one_key(Spelling::Key);
    }

    negative_control!(
        the_free_fall_masses_ratio_is_one_key,
        "masses stored as typed",
        expected = "two spellings of one system are two keys",
        check_one_key(Spelling::AsTyped)
    );

    // Pass criterion, written before the run: `masses_edit` refuses a zero, a negative, a NaN and a 1e-60 mass. The
    // last is a valid f64 key (`ChartId::third_body` alone accepts it) that the f32 chart cannot hold, so only
    // `masses_edit`'s own check refuses it. Control: the same masses through `ChartId::third_body` alone, which makes a
    // key out of 1e-60.
    fn check_refusals(by_id_alone: bool) {
        let base = Preset::FreeFall.sim();
        let edit = |r: [f64; 3]| {
            if by_id_alone {
                engine::contract::sim_config::ChartId::third_body(r).is_some()
            } else {
                engine::outcome_presets::masses_edit(&base, r).is_some()
            }
        };
        for bad in [
            [1.0, 0.0, 1.0],
            [1.0, -1.0, 1.0],
            [1.0, f64::NAN, 1.0],
            [1.0, 1e-60, 1.0],
        ] {
            assert!(!edit(bad), "the masses {bad:?} made a key");
        }
    }

    #[test]
    fn free_fall_masses_that_are_no_system_are_refused() {
        check_refusals(false);
    }

    negative_control!(
        free_fall_masses_that_are_no_system_are_refused,
        "the id alone, which holds a mass of 1e-60",
        expected = "made a key",
        check_refusals(true)
    );

    fn check_free_fall_field(spelling: Spelling) {
        let key = free_fall_key([3.0, 4.0, 5.0], spelling);
        let st = stored(&key, 8);
        assert!(
            st.field
                .outcomes
                .iter()
                .all(|o| o.state != STATE_DECODE_FAILED),
            "a free-fall sample failed to decode"
        );
    }

    #[test]
    fn the_free_fall_preset_is_a_field() {
        check_free_fall_field(Spelling::Key);
    }

    negative_control!(
        the_free_fall_preset_is_a_field,
        "masses stored as typed, which the field refuses",
        expected = "a field",
        check_free_fall_field(Spelling::AsTyped)
    );

    // Pass criteria for the save and the load: the view record of the free-fall preset at 3:4:5 restores to the same
    // key (equal as a value, equal in its canonical text, and the masses and window equal bit for bit), and the
    // restored key's quad is the original's. Control: a record of 3:4:6 does not reproduce the 3:4:5 view.

    fn check_round_trip(record_of: [f64; 3]) {
        use engine::contract::view_state::{export, restore};
        let sim = free_fall_key([3.0, 4.0, 5.0], Spelling::Key);
        let record = export(&free_fall_key(record_of, Spelling::Key)).expect("a canonical text");
        let back = restore(&record).expect("the record restores");
        assert_eq!(back, sim, "the record does not reproduce the view");
        assert_eq!(
            export(&back).expect("a canonical text"),
            export(&sim).expect("a canonical text"),
            "the record does not reproduce the view: its text differs"
        );
        let (ChartId::ThirdBody { masses: a }, ChartId::ThirdBody { masses: b }) =
            (back.chart.id, sim.chart.id)
        else {
            panic!("the restored chart is not the free-fall plane");
        };
        assert_eq!(
            a.map(f64::to_bits),
            b.map(f64::to_bits),
            "the record does not reproduce the view: masses"
        );
        assert_eq!(
            engine::quadtree::Quad::root(8).sim(&back),
            engine::quadtree::Quad::root(8).sim(&sim),
            "the record does not reproduce the view: quad"
        );
    }

    #[test]
    fn a_saved_free_fall_view_round_trips() {
        check_round_trip([3.0, 4.0, 5.0]);
    }

    negative_control!(
        a_saved_free_fall_view_round_trips,
        "a record of other masses",
        expected = "the record does not reproduce the view",
        check_round_trip([3.0, 4.0, 6.0])
    );

    // Pass criterion: on every preset's chart, a held `L_z` and a window past a repeating axis's first period included,
    // the start under each point of a 5 × 5 grid of the window is the field's own decode there, bit for bit. Control: the
    // point's mirror across the window.
    fn check_start_is_the_fields(preset: Preset, mirrored: bool) {
        let mut sim = preset.sim();
        if preset == Preset::ShapeSphere {
            let w = &mut sim.chart.window;
            w.centre[0] += 3.0 * w.half[0];
        }
        let marcher = engine::field::Marcher::new(&sim, [5, 5], false).expect("a marcher");
        for i in 0..25 {
            let (s, t) = (((i % 5) as f64 + 0.5) / 5.0, ((i / 5) as f64 + 0.5) / 5.0);
            let at = [if mirrored { 1.0 - s } else { s }, t];
            let field = marcher.decoded(i).expect("a decode");
            assert_eq!(
                engine::inspector::sonify::start_at(&sim, at).expect("a start"),
                engine::contract::sample::Start::new(&field.ic, field.degenerate),
                "{}: not the field's decode at {at:?}",
                preset.id()
            );
        }
    }

    #[test]
    fn a_listen_start_is_the_fields_decode() {
        for preset in Preset::ALL {
            check_start_is_the_fields(preset, false);
        }
    }

    negative_control!(
        a_listen_start_is_the_fields_decode,
        "the mirrored point",
        expected = "not the field's decode",
        check_start_is_the_fields(Preset::LzEnergy, true)
    );

    /// The `(L_z, E)` preset's frozen shape is the equilateral triangle: the decoded potential is `−1/(3√3)` at equal
    /// masses, and `K_max` is its magnitude, so `E` runs from `U` to 0. Criterion: `|U + K_max| < 1e-6`.
    fn check_potential(k_max_offset: f32) {
        let PresetChart::LzEnergy(le) = Preset::LzEnergy.chart() else {
            panic!("another chart");
        };
        let sim = Preset::LzEnergy.sim();
        let d = decode_held_with::<_, Defaults>(&le, [0.5, 0.5], &sim, None, None).expect("decode");
        assert!(d.degenerate.is_none(), "the apex pixel decodes degenerate");
        let u = potential(&d.ic);
        let k_max = f64::from(le.0.k_max + k_max_offset);
        assert!(
            (u + k_max).abs() < 1e-6,
            "K_max is not |U|: U = {u}, K_max = {k_max}"
        );
    }

    #[test]
    fn lz_energy_potential() {
        check_potential(0.0);
    }

    negative_control!(
        lz_energy_potential,
        "a K_max off by 1e-3 is not the triangle's |U|",
        expected = "K_max is not |U|",
        check_potential(1e-3)
    );

    /// The landmark of the `(L_z, E)` preset: at `(s, t) = (1, ½)`, on the parabola's edge at `K = |U|/2`, the start is
    /// the Lagrange circular orbit, `p_i = m_i ω J r_i` with `ω² = M/a³ = 1/(3√3)` (the side `a = √3`); `(0, ½)` is
    /// the same orbit turned the other way. Criterion: every momentum within `1e-6`. The control point `(1, ¼)` is on
    /// the same edge but at `K = |U|/4`, a rigid rotation too fast for a circular orbit's `ω`, and must fail.
    fn check_lagrange_orbit(t: f64) {
        let PresetChart::LzEnergy(le) = Preset::LzEnergy.chart() else {
            panic!("another chart");
        };
        let sim = Preset::LzEnergy.sim();
        let w = (1.0 / (3.0 * 3.0_f64.sqrt())).sqrt();
        for (s, sign) in [(1.0, 1.0), (0.0, -1.0)] {
            let ic = decode_held_with::<_, Defaults>(&le, [s, t], &sim, None, None)
                .expect("decode")
                .ic;
            for i in 0..3 {
                let jr = [-ic.r[i][1], ic.r[i][0]];
                for (k, jrk) in jr.iter().enumerate() {
                    let want = sign * ic.m[i] * w * jrk;
                    assert!(
                        (ic.p[i][k] - want).abs() < 1e-6,
                        "not the Lagrange circular orbit at (s, t) = ({s}, {t}): body {i}, component {k}: {} against {want}",
                        ic.p[i][k]
                    );
                }
            }
        }
    }

    #[test]
    fn lz_energy_edge_is_the_lagrange_orbit() {
        check_lagrange_orbit(0.5);
    }

    negative_control!(
        lz_energy_edge_is_the_lagrange_orbit,
        "the edge at a quarter of |U| is a faster rotation than the circular orbit's",
        expected = "not the Lagrange circular orbit",
        check_lagrange_orbit(0.25)
    );

    /// The landmark of the simplex preset: at the Burrau marker (the Burrau masses 5:4:3 over 12, at `ν₀ = ½`) the start is
    /// the rigid rotation of the 3:4:5 triangle with `L_z = L*` and `K = L*²/2I`, `I = 1`. Criteria: `|L_z − L*| <
    /// 1e-14` and `|K − L*²/2| < 1e-12` (f64 decode); the control, the hold off, is the rest start, `K = 0`.
    fn check_marker(hold: bool) {
        let PresetChart::MassSimplex(ms) = Preset::RotatingSimplex.chart() else {
            panic!("another chart");
        };
        let l = Preset::RotatingSimplex.lz_star().expect("held");
        let [u, v] = ms.marker();
        let sim = Preset::RotatingSimplex.sim();
        let ic = decode_held_with::<_, Defaults>(&ms, [u, v], &sim, None, hold.then_some(l))
            .expect("decode")
            .ic;
        assert!(
            (lz(&ic) - l).abs() < 1e-14,
            "the marker's L_z is not L*: {}",
            lz(&ic)
        );
        assert!(
            (kinetic(&ic) - 0.5 * l * l).abs() < 1e-12,
            "the marker's K is not L*²/2I: {}",
            kinetic(&ic)
        );
        let masses = ic.m.map(|m| m * 12.0);
        for (m, want) in masses.iter().zip([5.0, 4.0, 3.0]) {
            assert!(
                (m - want).abs() < 2e-3,
                "the marker's masses are not 5:4:3: {masses:?}"
            );
        }
    }

    #[test]
    fn rotating_simplex_marker_is_the_rigid_rotation() {
        check_marker(true);
    }

    negative_control!(
        rotating_simplex_marker_is_the_rigid_rotation,
        "with the hold off the marker is the rest start, with no angular momentum",
        expected = "the marker's L_z is not L*",
        check_marker(false)
    );

    /// A preset's command, applied under one history key as the app applies it, gives the preset's key and is one undo:
    /// the chart, hold, horizon and stop option are the preset's, and one undo returns the key it started from. The
    /// control leaves the last edit out of the command, so the key is not the preset's.
    fn check_preset_command(skip_last: bool) {
        use engine::contract::interface::EngineInterface;
        use engine::contract::render_state::{
            Hover, Overlays, Palette, Playhead, RenderState, StainGraph,
        };
        use engine::contract::set_field::{Edit, HistoryKey, SetField};
        use engine::contract::store::StateStore;
        let start = super::sim_at(50.0);
        let mut store = StateStore::new(
            start.clone(),
            RenderState {
                stain_graph: StainGraph::new(),
                overlays: Overlays::default(),
                hover: Hover::default(),
                palette: Palette {},
                playhead: Playhead { t: 0.0 },
                debug_view: false,
                time_axis: None,
            },
        );
        let preset = Preset::RotatingSimplex;
        let mut edits = preset.edits(&start);
        if skip_last {
            edits.pop();
        }
        let key = HistoryKey(7);
        for edit in edits {
            store.set_field_under(
                SetField {
                    edit: Edit::Sim(edit),
                    no_history: false,
                },
                key,
            );
        }
        store.end_key(key);
        let own = preset.sim();
        let now = store.snapshot().sim;
        assert!(
            now.chart == own.chart && now.horizon == own.horizon && now.escape.stop_on_escape,
            "the command does not give the preset's key"
        );
        store.undo();
        let after = store.snapshot();
        assert_eq!(
            (after.sim.chart, after.history.undo_depth),
            (start.chart, 0),
            "one undo does not return the key the preset started from"
        );
    }

    #[test]
    fn a_preset_command_is_one_undo() {
        check_preset_command(false);
    }

    negative_control!(
        a_preset_command_is_one_undo,
        "a command short of its last edit does not give the preset's key",
        expected = "does not give the preset's key",
        check_preset_command(true)
    );

    /// A held `L_z` the f32 uniform cannot carry exactly lands on the field as the f32 the GPU is given: with
    /// `L* = 0.27`, a sample's `L_z` is `0.27f32` widened (criterion `1e-12`), not `0.27`.
    fn check_hold_is_the_uniforms_value(expect: f64) {
        let mut sim = Preset::RotatingSimplex.sim();
        sim.chart.lz_star = Some(0.27);
        let marcher = Marcher::new(&sim, [2, 2], false).expect("a field");
        let held = lz(&marcher.decoded(0).expect("decode").ic);
        assert!(
            (held - expect).abs() < 1e-12,
            "the field's held L_z is not the uniform's value: {held} against {expect}"
        );
    }

    #[test]
    fn the_field_holds_the_uniforms_value() {
        check_hold_is_the_uniforms_value(f64::from(0.27_f32));
    }

    negative_control!(
        the_field_holds_the_uniforms_value,
        "the f64 0.27 is not the f32 the uniform carries",
        expected = "not the uniform's value",
        check_hold_is_the_uniforms_value(0.27)
    );

    /// The listen job's run starts from the chart the field is computed with: on the simplex preset, the run at a point
    /// starts from an IC with `L_z = L*` (criterion `1e-12`), the same IC the field's decode gives there. The control
    /// builds the run from the latent chart's decode of the same point, which has another `L_z`.
    fn check_listen_follows_the_chart(latent_decode: bool) {
        use engine::inspector::sonify::Run;
        let sim = Preset::RotatingSimplex.sim();
        let l = sim.chart.lz_star.expect("held");
        let at = [0.37, 0.52];
        let run = if latent_decode {
            let uv = sim.chart.window.at(at[0], at[1]);
            let out = engine::decode_dispatch::decode_only::<kernel::chart::Latent<f32>, Defaults>(
                &engine::field::latent(&sim),
                uv,
                &sim,
            )
            .expect("decode");
            Run::of_ic(&out.ic, &sim).expect("run")
        } else {
            {
                let start = engine::inspector::sonify::start_at(&sim, at).expect("start");
                Run::of_ic(&start.ic(), &sim).expect("run")
            }
        };
        let from_run: f64 = (0..3)
            .map(|i| run.m[i] * (run.r[0][i][0] * run.v[0][i][1] - run.r[0][i][1] * run.v[0][i][0]))
            .sum();
        assert!(
            (from_run - l).abs() < 1e-12,
            "the listen run's L_z is not L*: {from_run} against {l}"
        );
    }

    #[test]
    fn the_listen_run_follows_the_chart() {
        check_listen_follows_the_chart(false);
    }

    negative_control!(
        the_listen_run_follows_the_chart,
        "a run built from the latent chart's decode of the same point has another L_z",
        expected = "the listen run's L_z is not L*",
        check_listen_follows_the_chart(true)
    );

    /// The held `L_z` reaches the field through the sim key: every sample the field decodes for the simplex preset has
    /// `L_z = L*` (criterion `1e-14` in f64), and the same key with the hold removed decodes at rest. A key that holds
    /// `L_z` on the `(L_z, E)` chart, where `L_z` is an axis, is refused when the field is made.
    fn check_hold_reaches_the_field(drop_hold: bool) {
        let mut sim = Preset::RotatingSimplex.sim();
        let l = sim.chart.lz_star.expect("held");
        if drop_hold {
            sim.chart.lz_star = None;
        }
        let marcher = Marcher::new(&sim, [6, 6], false).expect("a field");
        for i in 0..36 {
            let ic = marcher.decoded(i).expect("decode").ic;
            assert!(
                (lz(&ic) - l).abs() < 1e-14,
                "the field's sample {i} does not carry the held L_z: {}",
                lz(&ic)
            );
        }
    }

    #[test]
    fn the_held_lz_reaches_the_field() {
        check_hold_reaches_the_field(false);
        let mut axis = Preset::LzEnergy.sim();
        axis.chart.lz_star = Some(0.1);
        let refused = Marcher::new(&axis, [2, 2], false).err().expect("refused");
        assert!(
            refused.to_string().contains("L_z as an axis"),
            "the refusal does not name the axis: {refused}"
        );
    }

    negative_control!(
        the_held_lz_reaches_the_field,
        "a key with the hold removed decodes at rest, with no angular momentum",
        expected = "does not carry the held L_z",
        check_hold_reaches_the_field(true)
    );

    /// What each preset's field shows at `n × n`. Criteria, written before the run: no sample is `decode_failed`; at
    /// most 10 % are `running` at the horizon, so the cap does not decide the picture; each of the three bodies
    /// escapes in at least one sample; some samples collide; and with the stop option on the escapers' `t_end` takes at
    /// least 8 distinct values, where with it off every escaper of a live label that held to the horizon has
    /// `t_end = T`, a flat layer. The numbers are printed.
    fn check_field(preset: Preset, n: usize, stop: bool) {
        let mut sim = preset.sim();
        sim.escape.stop_on_escape = stop;
        let st = stored(&sim, n);
        let tally = Tally::of(&st.field);
        let mut bodies = [0usize; 3];
        let mut collisions = 0;
        let mut ends = std::collections::BTreeSet::new();
        for (o, r) in st.field.outcomes.iter().zip(&st.records) {
            assert_ne!(o.state, STATE_DECODE_FAILED, "a sample failed to decode");
            if o.state == STATE_COLLISION {
                collisions += 1;
            }
            if o.state == STATE_ESCAPE && o.detail < 3 {
                bodies[o.detail as usize] += 1;
                ends.insert(r.read(&st.read).t_end_step);
            }
        }
        eprintln!(
            "{} stop={stop} {n}x{n}: running {}, escapers by body {bodies:?}, collisions {collisions}, distinct escaper t_end {}",
            preset.id(),
            tally.running,
            ends.len()
        );
        assert!(
            tally.running * 10 <= tally.samples,
            "over a tenth of the samples are still running at the horizon"
        );
        assert!(
            bodies.iter().all(|b| *b > 0),
            "a body never escapes: {bodies:?}"
        );
        assert!(collisions > 0, "no sample collides");
        assert!(
            st.field.outcomes.iter().all(|o| o.state != STATE_RUNNING),
            "a sample is running"
        );
        assert!(
            ends.len() >= 8,
            "the escapers' t_end layer is flat: {} distinct values",
            ends.len()
        );
    }

    #[test]
    fn the_presets_show_outcome_escaper_and_t_end() {
        check_field(Preset::LzEnergy, 12, true);
        check_field(Preset::RotatingSimplex, 20, true);
    }

    negative_control!(
        the_presets_show_outcome_escaper_and_t_end,
        "with the stop option off the escapers' t_end is the horizon, a flat layer",
        expected = "the escapers' t_end layer is flat",
        check_field(Preset::LzEnergy, 12, false)
    );

    /// The provenance is the live key's: a rule, a horizon or a stop option changed on the key changes the text.
    /// Criteria: the text names the key's horizon, Fewbody's tolerance `δ`, the window mark, the hold and the chart's
    /// parameters, and for a changed key the changed value.
    fn check_provenance(horizon: f64) {
        let preset = Preset::RotatingSimplex;
        let mut sim = preset.sim();
        sim.horizon.t = 25.0;
        let lines = provenance(
            preset,
            &sim,
            Some(Tally {
                samples: 400,
                running: 4,
            }),
        )
        .join("\n");
        let shown = engine::outcome_presets::provenance(
            preset,
            &{
                let mut s = sim.clone();
                s.horizon.t = horizon;
                s
            },
            None,
        )
        .join("\n");
        assert!(
            shown.contains("T = 25"),
            "the provenance does not state the key's horizon"
        );
        for needle in [
            "Fewbody (Fregeau et al. 2004 §3.3.5)",
            "δ = 0.00001",
            "L_z = 0.25",
            "ν₀ = 0.5",
            "running at T: 4 of 400 samples (1.00 %)",
            "the first label stops the march and stays",
        ] {
            assert!(
                lines.contains(needle),
                "the provenance lacks {needle:?}:\n{lines}"
            );
        }
        sim.escape.stop_on_escape = false;
        assert!(
            provenance(preset, &sim, None)
                .join("\n")
                .contains("an escaper's t_end is T"),
            "the provenance does not follow the stop option"
        );
    }

    /// The held line is the key's: a hold edited on the key, or taken off, changes the text, and the chart line names
    /// the key's own parameters. Criteria: with `L_z = 0.5` the text says `L_z = 0.5` and never `0.25`; with no hold it
    /// says the start is released from rest; a key naming another `ν₀` is shown with that `ν₀`.
    fn check_held_follows_key(edit: bool) {
        let preset = Preset::RotatingSimplex;
        let mut sim = preset.sim();
        if edit {
            sim.chart.lz_star = Some(0.5);
        }
        let text = provenance(preset, &sim, None).join("\n");
        assert!(
            text.contains("held: L_z = 0.5") && !text.contains("0.25"),
            "the provenance does not follow the key's held L_z:\n{text}"
        );
        if edit {
            sim.chart.lz_star = None;
            sim.chart.id = ChartId::MassSimplex {
                nu0: 0.3,
                eps_m: 1e-4,
                tilt: None,
            };
        }
        let text = provenance(preset, &sim, None).join("\n");
        assert!(
            text.contains("held: none; released from rest") && text.contains("ν₀ = 0.3"),
            "the provenance does not follow the key's chart:\n{text}"
        );
    }

    #[test]
    fn the_provenance_follows_the_held_value() {
        check_held_follows_key(true);
    }

    negative_control!(
        the_provenance_follows_the_held_value,
        "a key left at the preset's own hold is shown with the preset's value",
        expected = "does not follow the key's held L_z",
        check_held_follows_key(false)
    );

    #[test]
    fn the_provenance_is_the_live_key() {
        check_provenance(25.0);
    }

    negative_control!(
        the_provenance_is_the_live_key,
        "a provenance read from the preset's own horizon does not state the key's",
        expected = "does not state the key's horizon",
        check_provenance(50.0)
    );
}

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

// Pass criteria for the free-fall plane's symmetry, written before the runs. The 32 × 32 field over `[−1.5, 1.5]²`
// (centre 0, even side: no pixel on an axis, and pixel `(x, y)` mirrors to `(31 − x, y)` and `(x, 31 − y)`), equal
// masses, horizon 13:
//
// - `free_fall_top_bottom`: the decode of `(u, −v)` is the bit mirror of `(u, v)`'s (every `x` and `m` equal in bits,
//   every `y` negated, `p` likewise), and the field's outcome of `(u, −v)` equals `(u, v)`'s in state and detail. A
//   pixel may differ in the outcome only if it disagrees with itself under a one-ulp nudge of its own start (the
//   f64 march has no outcome classifier to compare the f32 one with; the nudge is the rounding-scale test the
//   decision rests on); the count is printed, and must be at most a tenth of the pixels (102 of 1024). The decode's
//   mirror has no exemption. The nudge is marched by `Marcher::traced_ic`, the march `sample` takes, from the decode's
//   own degenerate tag.
// - `free_fall_left_right`: the outcome of `(−u, v)` is `(u, v)`'s with the bodies 0 and 1 exchanged: state equal, and
//   detail `0 ↔ 1` (`2` fixed) for a collision or an escape, equal for a bound outcome. The same exemption.
//   A mirror that differs where nothing is chaotic is a bug.
// - Control: masses 3:4:5, where the top-bottom check (asserted first, in the same control) passes and the left-right
//   check fails: the plane is no longer left-right symmetric. Second control: one pixel in five has its mirror marched
//   from a start with body 2's `x` moved by 0.01 (a small local asymmetry, a minority of pixels); both checks must
//   fail, so the exemption cannot hide it.

fn symmetry_field(m: [f64; 3]) -> Marcher {
    let mut sim = free_fall(m, [0.0, 0.0]);
    sim.chart.window.half = [1.5, 1.5];
    Marcher::new(&sim, [32, 32], false).expect("the march")
}

const SIDE: usize = 32;

/// Whether sample `i` disagrees with itself under a one-ulp nudge of body 2's start.
fn rounding_sensitive(marcher: &Marcher, i: usize) -> bool {
    let d = marcher.decoded(i).expect("decode");
    let ic = engine::first_slice::narrow(&d.ic);
    let mut nudged = ic;
    nudged.r[2][0] = f32::from_bits(nudged.r[2][0].to_bits() + 1);
    nudged.r[2][1] = f32::from_bits(nudged.r[2][1].to_bits() + 1);
    let march = |start| marcher.traced_ic(start, d.degenerate, &mut NoTap);
    march(&ic) != march(&nudged)
}

/// How the mirrored sample `j` of sample `i` ends: the field's march, or with `skew` non-zero, for one pixel in five,
/// from a start with body 2's `x` moved by `skew` (a planted asymmetry).
fn mirror_outcome(marcher: &Marcher, i: usize, j: usize, skew: f32) -> Outcome {
    if skew == 0.0 || i % 5 != 2 {
        return marcher.sample(j).expect("march").0;
    }
    let d = marcher.decoded(j).expect("decode");
    let mut ic = engine::first_slice::narrow(&d.ic);
    ic.r[2][0] += skew;
    marcher.traced_ic(&ic, d.degenerate, &mut NoTap)
}

fn mirrored(i: usize, flip_x: bool) -> usize {
    let (x, y) = (i % SIDE, i / SIDE);
    if flip_x {
        y * SIDE + (SIDE - 1 - x)
    } else {
        (SIDE - 1 - y) * SIDE + x
    }
}

fn check_top_bottom(m: [f64; 3], skew: f32) {
    let marcher = symmetry_field(m);
    let (mut exempt, mut checked) = (0, 0);
    for i in 0..marcher.len() {
        let j = mirrored(i, false);
        let (a, b) = (
            marcher.decoded(i).expect("decode").ic,
            marcher.decoded(j).expect("decode").ic,
        );
        for k in 0..3 {
            assert_eq!(
                a.m[k].to_bits(),
                b.m[k].to_bits(),
                "top-bottom: mass {k} of sample {i}"
            );
            for (c, sign) in [(0, 1.0), (1, -1.0)] {
                for (name, x, y) in [("r", a.r[k][c], b.r[k][c]), ("p", a.p[k][c], b.p[k][c])] {
                    assert_eq!(
                        // `+ 0.0` reads a negated zero as zero: only the sign of a zero differs.
                        (x + 0.0).to_bits(),
                        (sign * y + 0.0).to_bits(),
                        "top-bottom: {name}[{k}][{c}] of sample {i} is not the bit mirror of sample {j}'s"
                    );
                }
            }
        }
        let (oa, ob) = (
            marcher.sample(i).expect("march").0,
            mirror_outcome(&marcher, i, j, skew),
        );
        if oa != ob {
            assert!(
                rounding_sensitive(&marcher, i) || rounding_sensitive(&marcher, j),
                "top-bottom: sample {i} ends {oa:?} but its mirror {j} ends {ob:?}, and neither is rounding-sensitive"
            );
            exempt += 1;
        }
        checked += 1;
    }
    println!(
        "free_fall_top_bottom {m:?}: {checked} samples, {exempt} differ and are rounding-sensitive"
    );
    assert!(
        exempt * 10 <= checked,
        "top-bottom: {exempt} of {checked} samples differ, more than a tenth"
    );
}

/// `outcome` with bodies 0 and 1 exchanged.
fn exchanged(o: Outcome) -> Outcome {
    let swap = o.state == STATE_COLLISION || o.state == engine_state_escape();
    Outcome {
        state: o.state,
        detail: if swap {
            [1, 0, 2][o.detail as usize]
        } else {
            o.detail
        },
    }
}

fn engine_state_escape() -> u32 {
    kernel::payload::STATE_ESCAPE
}

fn check_left_right(m: [f64; 3], skew: f32) {
    let marcher = symmetry_field(m);
    let (mut exempt, mut checked) = (0, 0);
    for i in 0..marcher.len() {
        let j = mirrored(i, true);
        let (oa, ob) = (
            marcher.sample(i).expect("march").0,
            mirror_outcome(&marcher, i, j, skew),
        );
        if exchanged(oa) != ob {
            assert!(
                rounding_sensitive(&marcher, i) || rounding_sensitive(&marcher, j),
                "left-right mirror: sample {i} ends {oa:?} but its mirror {j} ends {ob:?}, and neither is \
                 rounding-sensitive"
            );
            exempt += 1;
        }
        checked += 1;
    }
    println!(
        "free_fall_left_right {m:?}: {checked} samples, {exempt} differ and are rounding-sensitive"
    );
    assert!(
        exempt * 10 <= checked,
        "left-right mirror: {exempt} of {checked} samples differ, more than a tenth"
    );
}

#[test]
fn free_fall_top_bottom() {
    check_top_bottom([1.0; 3], 0.0);
}

#[test]
fn free_fall_left_right() {
    check_left_right([1.0; 3], 0.0);
}

negative_control!(
    free_fall_top_bottom,
    "masses 3:4:5, where the left-right mirror breaks and the top-bottom one holds",
    expected = "left-right mirror",
    {
        check_top_bottom([3.0, 4.0, 5.0], 0.0);
        check_left_right([3.0, 4.0, 5.0], 0.0);
    }
);

negative_control!(
    free_fall_left_right,
    "masses 3:4:5 against the left-right mirror",
    expected = "left-right mirror",
    check_left_right([3.0, 4.0, 5.0], 0.0)
);

#[test]
fn free_fall_a_local_asymmetry_is_not_exempt() {
    check_top_bottom([1.0; 3], 0.0);
    check_left_right([1.0; 3], 0.0);
}

negative_control!(
    free_fall_a_local_asymmetry_is_not_exempt,
    "one pixel in five with its mirror started 0.01 off in body 2's x",
    expected = "top-bottom: sample",
    check_top_bottom([1.0; 3], 0.01)
);

mod dispatch_bound {
    //! Every chunk is bounded, and the survey's march never dispatches more than a bounded chunk's work
    //! (`engine::flat_grid::Chunk`, `Survey::march`): a dispatch that runs for seconds trips a driver's watchdog, which
    //! loses the device in every process on the card. The rounds are the CPU arm's (`engine::flat_grid::cpu_rounds`),
    //! the pair entry's own lane under the uniform `Survey::rounds` writes, so no device is needed.
    //!
    //! **The criteria, fixed before the first run.**
    //! - A chunk over [`CHUNK_WORK`] is refused (`Chunk::work` at the bound and one past it, and at `u32::MAX`),
    //!   and every chunk built, the register's and those of 1 to `u32::MAX` intervals, has a work bound of at most
    //!   [`CHUNK_WORK`].
    //! - In the register's chunk ([`Chunk::MARCH`]), for every pair with a lane, every slot's work in every round, its
    //!   stepper calls (retakes too) at the pair's [`call_work`], is under [`CHUNK_WORK`] before the round's last
    //!   interval: the march tests the bound before each interval, so it starts its last interval below the bound. Each
    //!   interval takes at most the register's cap and one step. The intervals are read off the same march one interval a
    //!   round. The default pair's march takes more than one round, so the bound is reached.
    //! - For every pair with a lane, the march in the register's chunk leaves the `SimState` slots, the marks and the
    //!   words the unbounded march leaves, word for word (the word marched); the default pair's takes more than one
    //!   round.
    //!
    //! **Controls.** A constructor that lets a chunk over the bound through fails the first. The chunk counted in calls,
    //! not work (the register's interval cap of calls, whatever a call costs), fails the second. The default pair's chunks
    //! re-registering at each round fail the third.

    use engine::contract::sim_config::{Integrator, Regularisation, Stepper};
    use engine::field::{call_work, CHUNK_WORK};
    use engine::first_slice::{narrow, uniforms};
    use engine::flat_grid::{cpu_rounds, survey_uniforms, Chunk, CpuSurvey, Slots};
    use engine::variants::plain_lane;
    use kernel::decode::Ic;
    use kernel::stage::survey::{load_mark, load_state, mark_words, state_words, SurveyUniforms};
    use validation::negative_control;

    /// The horizon of the bound's fixtures: long enough that the hierarchical triple's tight binary takes several
    /// chunks.
    const T: f64 = 60.0;

    /// Panics unless `make` refuses a chunk over the bound and builds one at it, and every chunk built holds the bound.
    fn check_refused(make: fn(u32) -> Result<Chunk, engine::compute::ComputeError>) {
        for over in [CHUNK_WORK + 1, u32::MAX] {
            assert!(
                make(over).is_err(),
                "a chunk of {over} units, over the bound of {CHUNK_WORK}, was built"
            );
        }
        let at = make(CHUNK_WORK).unwrap_or_else(|e| panic!("{e}"));
        let built = [
            at,
            Chunk::MARCH,
            Chunk::intervals(1),
            Chunk::intervals(u32::MAX),
        ];
        for c in built {
            assert!(
                c.work_bound() <= CHUNK_WORK,
                "{c:?}: a work bound over {CHUNK_WORK}"
            );
        }
    }

    #[test]
    fn chunk_over_the_bound_refused() {
        check_refused(Chunk::work);
    }

    negative_control!(
        chunk_over_the_bound_refused,
        "a constructor that builds a chunk over the bound by clamping it",
        expected = "over the bound of",
        check_refused(|w| Chunk::work(w.min(CHUNK_WORK)))
    );

    /// A hierarchical triple: a tight equal-mass binary, period about 0.6, with a light body far out.
    fn hierarchy() -> Ic<f64> {
        let m: [f64; 3] = [0.45, 0.45, 0.1];
        let a: f64 = 0.2;
        let v = ((m[0] + m[1]) / a).sqrt();
        let mut ic = Ic {
            m,
            r: [[-a / 2.0, 0.0], [a / 2.0, 0.0], [3.0, 0.0]],
            p: [[0.0, -m[0] * v / 2.0], [0.0, m[1] * v / 2.0], [0.0, 0.0]],
        };
        let total: f64 = m.iter().sum();
        let com = [0, 1].map(|k| (0..3).map(|j| m[j] * ic.r[j][k]).sum::<f64>() / total);
        for r in &mut ic.r {
            r[0] -= com[0];
            r[1] -= com[1];
        }
        kernel::canon::canonicalise(&ic).ic
    }

    /// The hierarchical triple and the figure-eight to `T`, a slot each, and their uniform.
    fn fixtures() -> (
        Slots,
        SurveyUniforms,
        kernel::driver::substep::NsubThresholds,
    ) {
        let key = uniforms(T).expect("the march key");
        let ics = [
            narrow(&hierarchy()),
            narrow(&validation::drift::figure_eight().ic),
        ];
        let mut slots = Slots::with_capacity(ics.len());
        for ic in &ics {
            slots.push(ic, None, key.radius, u32::MAX);
        }
        let u = survey_uniforms(&key, slots.len() as u32).expect("uniform");
        (slots, u, key.loop_values.thresholds)
    }

    /// Every pair with a lane, the default first.
    fn pairs() -> Vec<Integrator> {
        let mut all = vec![Integrator::default()];
        for regularisation in Regularisation::ALL {
            for stepper in Stepper::ALL {
                let i = Integrator {
                    regularisation,
                    stepper,
                };
                if i != Integrator::default() && plain_lane(i).is_some() {
                    all.push(i);
                }
            }
        }
        all
    }

    /// A slot's stepper calls since `t = 0`: the carried running total, every call and retake counted, where the pair
    /// keeps one, else its accepted substeps (`none`, which retakes nothing).
    fn calls(b: &CpuSurvey, s: usize) -> u32 {
        let carried = load_mark(&b.marks, s * mark_words()).carried.steps;
        carried.max(load_state(&b.states, s * state_words()).total_substeps)
    }

    /// Each slot's calls at each of its interval ends, the march run one interval a round: where each interval of the
    /// march ended, read off the march itself.
    fn interval_ends(pair: Integrator) -> Vec<Vec<u32>> {
        let (slots, u, th) = fixtures();
        let n = slots.len();
        let mut ends = vec![vec![0u32]; n];
        let mut note = |b: &CpuSurvey| {
            for (s, e) in ends.iter_mut().enumerate() {
                let c = calls(b, s);
                if Some(&c) != e.last() {
                    e.push(c);
                }
            }
        };
        let (b, _) = cpu_rounds(
            plain_lane(pair).expect("a lane"),
            &u.marching_words(true).chunked(1, u32::MAX),
            &th,
            &slots,
            |_, b| {
                note(b);
                true
            },
        );
        note(&b);
        ends
    }

    /// `pair`'s march of the fixtures, the word marched, in rounds of `chunk_of(pair, u)`, `fault` run between rounds:
    /// where `held`, panics unless every slot's work in every round is under [`CHUNK_WORK`] before the round's last
    /// interval, and no interval takes more than the register's cap and one step. Returns what the march left and the
    /// rounds it took.
    fn march(
        pair: Integrator,
        chunk_of: fn(Integrator, SurveyUniforms) -> SurveyUniforms,
        held: bool,
        fault: fn(&mut CpuSurvey),
    ) -> (CpuSurvey, u32) {
        let (slots, u, th) = fixtures();
        let lane = plain_lane(pair).expect("a lane");
        let n = slots.len();
        let unit = u64::from(call_work(pair));
        let ends = if held {
            interval_ends(pair)
        } else {
            vec![vec![0]; n]
        };
        if held {
            let cap = kernel::generated::constants::DISPATCH_CHUNK_SUBSTEPS;
            for (s, e) in ends.iter().enumerate() {
                let longest = e.windows(2).map(|w| w[1] - w[0]).max().unwrap_or(0);
                assert!(
                    longest <= cap + 1,
                    "{pair:?} slot {s}: an interval of {longest} calls, over the cap of {cap} and one step"
                );
            }
        }
        let mut before = vec![0u32; n];
        let (mut worst, mut longest) = (0, 0);
        let mut check = |round: u32, b: &CpuSurvey| {
            for (s, last) in before.iter_mut().enumerate() {
                let now = calls(b, s);
                if held && now > *last {
                    // The last interval of the round starts at the last interval end before `now`.
                    let start = ends[s]
                        .iter()
                        .copied()
                        .filter(|&e| e < now)
                        .max()
                        .unwrap_or(0)
                        .max(*last);
                    let work = u64::from(start - *last) * unit;
                    worst = worst.max(work);
                    longest = longest.max(u64::from(now - start) * unit);
                    assert!(
                        work < u64::from(CHUNK_WORK),
                        "{pair:?} round {round}, slot {s}: {work} units of work before the round's last interval, \
                         over the bound of {CHUNK_WORK}"
                    );
                }
                *last = now;
            }
        };
        let (b, rounds) = cpu_rounds(
            lane,
            &chunk_of(pair, u.marching_words(true)),
            &th,
            &slots,
            |round, b| {
                check(round, b);
                fault(b);
                true
            },
        );
        check(rounds, &b);
        let totals: Vec<u32> = (0..n).map(|s| calls(&b, s)).collect();
        eprintln!(
            "{pair:?}: {rounds} rounds, the most work of a round before its last interval {worst}, of a last interval \
             {longest}, calls {totals:?}"
        );
        (b, rounds)
    }

    /// The register's chunk.
    fn production(pair: Integrator, u: SurveyUniforms) -> SurveyUniforms {
        Chunk::MARCH.applied_to(u, pair)
    }

    /// The unbounded chunk: the CPU reference only, never a dispatch.
    fn unbounded(_: Integrator, u: SurveyUniforms) -> SurveyUniforms {
        u.chunked(u32::MAX, u32::MAX)
    }

    /// Every pair's march in the register's chunk holds the bound in every round; the default pair's takes more than
    /// one round.
    fn check_bound(chunk_of: fn(Integrator, SurveyUniforms) -> SurveyUniforms) {
        for pair in pairs() {
            let (_, rounds) = march(pair, chunk_of, true, |_| {});
            if pair == Integrator::default() {
                assert!(
                    rounds > 1,
                    "the default pair's march took one round: the bound was never reached"
                );
            }
        }
    }

    #[test]
    fn survey_march_dispatch_within_the_bound() {
        check_bound(production);
    }

    negative_control!(
        survey_march_dispatch_within_the_bound,
        "the chunk counted in calls, whatever a call costs: the interval cap's 16384 of them",
        expected = "before the round's last interval, over the bound",
        check_bound(|_, u| u.chunked(
            u32::MAX,
            kernel::generated::constants::DISPATCH_CHUNK_SUBSTEPS
        ))
    );

    /// Every slot's carried state cleared to unregistered, as a chunk that re-registers would start.
    #[cfg(feature = "controls")]
    fn reregister(b: &mut CpuSurvey) {
        use kernel::stage::survey::store_mark;
        for s in 0..b.marks.len() / mark_words() {
            let mut m = load_mark(&b.marks, s * mark_words());
            m.carried = kernel::driver::carried::Carried::unregistered();
            store_mark(&mut b.marks, s * mark_words(), &m);
        }
    }

    /// `pairs`' marches in the register's chunk, `fault` run between rounds, against the unbounded march: panics unless
    /// the `SimState` slots, the marks and the words are equal, word for word, and the chunked march took more than one
    /// round.
    fn check_words(pairs: &[Integrator], fault: fn(&mut CpuSurvey)) {
        for &pair in pairs {
            let (whole, one) = march(pair, unbounded, false, |_| {});
            assert_eq!(one, 1, "{pair:?}: the unbounded march took {one} rounds");
            let (cut, rounds) = march(pair, production, false, fault);
            if pair == Integrator::default() {
                assert!(rounds > 1, "{pair:?}: the register's chunk took one round");
            }
            for (what, a, b) in [
                ("SimState", &cut.states, &whole.states),
                ("mark", &cut.marks, &whole.marks),
                ("word", &cut.words, &whole.words),
            ] {
                assert!(
                    a == b,
                    "{pair:?} in {rounds} rounds of the register's chunk: other {what} words than the unbounded march"
                );
            }
        }
    }

    #[test]
    fn production_chunk_leaves_the_unbounded_words_every_pair() {
        check_words(&pairs(), |_| {});
    }

    negative_control!(
        production_chunk_leaves_the_unbounded_words_every_pair,
        "the default pair's chunks re-registering at each round",
        expected = "other SimState words than the unbounded march",
        check_words(&[Integrator::default()], reregister)
    );
}
