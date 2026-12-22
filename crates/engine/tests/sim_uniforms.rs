//! `SimUniforms` and dispatch's refusals (`engine::contract::sim_uniforms`, `engine::dispatch::validate`;
//! integrator_contract Part 3, Part 5; dd_simstate_payload §2, `times`; dd_generation_root §3.7, "Open"; R-86, R-132,
//! R-502, R-575, R-610, R-668; TASK-M3-06, TASK-M3-66):
//! - `sim_uniforms_defaults`: the default `SimUniforms` is Part 3's table, and `dt_macro = T/65535` above `T = 65.535`,
//!   `10⁻³` at and below it (REQ-INT-026).
//! - `horizon_refusal`: a `(T, dt_macro)` giving 65536 macro-steps is refused at dispatch and launches nothing, 65535
//!   is accepted; the other refusals' edges; the joint `total_substeps` bound; and a terminal sample's `t_end_step` is
//!   the latched step count (REQ-PAY-037). A non-finite or negative `r_coll` or `r_close`, and a `tau`, `eps_E` or
//!   `eps_L` not finite and positive (±0 included), each refused with its reason; `r_coll = 0` accepted (Part 7).
//! - `none_interval_refusal`: under none, a `Δ_sync` that is not a whole multiple of `dt_step`, and `M × N_max` above
//!   the interval step cap, are refused.
//! - `collision_softening_defaults`: `r_coll` nonzero and `epsilon` 0 by default, no co-moving field, and `epsilon > 0`
//!   tagged in the provenance and on the sim key (REQ-SYS-018); dispatch refuses every `epsilon` other than 0 until
//!   softened gravity is built (RQ-627).
//! - `sim_uniforms_nsub_table`: the table `SimUniforms` carries is the host generator's for a changed config, and
//!   dispatch returns the generator's refusal at `N_max = L_max + 1` and launches nothing (REQ-INT-028, in part; R-502).
//! - `horizon_default`: the default horizon, `T = 200`, and `T = 10`, 0.5 and 0.4 accepted; nothing in `[0.4, 200]`
//!   refused, and a `T` below 0.4 refused with its reason (REQ-INT-081).
//! - `units_refusal`: dispatch refuses `g` and `m_total` other than 1, each with its own refusal naming the field and
//!   its value, launches nothing for either, and dispatches `g = m_total = 1`; the sim key still moves with each
//!   (REQ-SYS-096).

use kernel::detect::collision::CollisionRadius;
use kernel::driver::march::march_detecting;
use std::cell::Cell;

use engine::contract::sim_uniforms::{dt_macro_for, horizon_steps, SimUniforms, Softening};
use engine::dispatch::validate::{
    check_none_interval, check_total_substeps, dispatch, validate, DispatchError, Validated,
};
use kernel::decode::{self, Latent};
use kernel::driver::march::WrapperUniforms;
use kernel::driver::nsub_table::{pack, threshold_bits, NsubConfig, NsubTableError};
use kernel::driver::substep::NsubThresholds;
use kernel::generated::links::Defaults;
use kernel::generated::nsub_thresholds::{DEFAULT_THRESHOLD_BITS, NSUB_TABLE_MAX};
use kernel::occupant::kdk::Kdk;
use kernel::payload::{sd_state, tm_t_end_step, STATE_BOUNDED};
use validation::negative_control;

/// A dispatch check: the sim key's `horizon_steps`, or its refusal.
type Check = dyn Fn(&SimUniforms) -> Result<u32, DispatchError>;

/// Dispatch's own check.
fn real(u: &SimUniforms) -> Result<u32, DispatchError> {
    validate(u).map(|v| v.horizon_steps())
}

/// `SimUniforms::default()` at the horizon `t`.
fn at(t: f64) -> SimUniforms {
    SimUniforms::default().with_horizon(t)
}

/// A table's bits, `THR[1] … THR[L_max]`, read back from its rows.
fn bits(table: &NsubThresholds) -> Vec<u32> {
    table
        .rows
        .iter()
        .flat_map(|row| row.to_array())
        .take(NSUB_TABLE_MAX)
        .collect()
}

// ── sim_uniforms_defaults (REQ-INT-026) ──────────────────────────────────────────────────────────────────────────

/// `u` is Part 3's table: `T_horizon = 50`, `dt_macro = 10⁻³`, `N_max = 64`, `r_sub = 0.05`, `gamma_sub = 1.5`,
/// `r_coll = 10⁻³`, `tau = 10⁻³`, the 0.4 escape window, the register's `Δ_sync = 1/8`, `r_close = 0.01`, `eps_E = eps_L = 10⁻⁶`, `G = M_total = 1`,
/// `epsilon = 0`, no `n_renorm` or `δ₀` yet, and the build-time table.
fn check_defaults(u: &SimUniforms) {
    let expected: [(&str, f64, f64); 15] = [
        ("T_horizon", u.t_horizon, 50.0),
        ("dt_macro", u.dt_macro, 1e-3),
        ("N_max", f64::from(u.n_max), 64.0),
        ("r_sub", u.r_sub, 0.05),
        ("gamma_sub", u.gamma_sub, 1.5),
        ("r_coll", u.r_coll, 1e-3),
        ("tau", u.tau, 1e-3),
        ("escape window", u.escape_window, 0.4),
        ("Δ_sync", u.delta_sync, 0.125),
        ("r_close", u.r_close, 0.01),
        ("eps_E", u.eps_e, 1e-6),
        ("eps_L", u.eps_l, 1e-6),
        ("G", u.g, 1.0),
        ("M_total", u.m_total, 1.0),
        ("epsilon", u.epsilon, 0.0),
    ];
    for (name, got, want) in expected {
        assert_eq!(
            got.to_bits(),
            want.to_bits(),
            "the default {name} is {got}, not Part 3's {want}"
        );
    }
    assert_eq!(
        u.n_renorm, None,
        "n_renorm has a default before REQ-INT-076"
    );
    assert_eq!(u.delta0, None, "δ₀ has a default before REQ-INT-076");
    assert_eq!(
        bits(&u.thresholds),
        DEFAULT_THRESHOLD_BITS,
        "the default table is not the build-time table"
    );
}

/// `dt_of` is `max(10⁻³, T/65535)`: `T/65535` above 65.535 where its quotient stays at 65535, `10⁻³` at and below.
fn check_dt_macro(dt_of: &dyn Fn(f64) -> f64) {
    for t in [65.536, 100.0, 150.0, 200.0] {
        let dt = dt_of(t);
        assert_eq!(dt, t / 65535.0, "dt_macro at T = {t} is {dt}, not T/65535");
        assert_eq!(horizon_steps(t, dt), 65535.0, "⌈T/dt_macro⌉ at T = {t}");
    }
    for t in [0.4, 0.5, 10.0, 50.0, 65.0, 65.535] {
        let dt = dt_of(t);
        assert_eq!(dt, 1e-3, "dt_macro at T = {t} is {dt}, not 10⁻³");
    }
    // 65.535 is the edge: 65.535/65535 rounds to 10⁻³ itself, so both arms agree there.
    assert_eq!(
        horizon_steps(65.535, dt_of(65.535)),
        65535.0,
        "⌈T/dt_macro⌉ at T = 65.535"
    );
    // At T = 65.538, T/65535 rounded to nearest gives a quotient whose ceiling is 65536; dt_macro is raised one ulp.
    let t = 65.538;
    assert_eq!(
        horizon_steps(t, t / 65535.0),
        65536.0,
        "the nearest dt_macro at {t}"
    );
    let dt = dt_of(t);
    assert_eq!(
        dt,
        (t / 65535.0).next_up(),
        "dt_macro at T = {t} is {dt}, not raised one ulp"
    );
    assert_eq!(horizon_steps(t, dt), 65535.0, "⌈T/dt_macro⌉ at T = {t}");
}

#[test]
fn sim_uniforms_defaults() {
    check_defaults(&SimUniforms::default());
}

negative_control!(
    sim_uniforms_defaults,
    "a horizon of 200 is not Part 3's default",
    expected = "the default T_horizon is 200",
    check_defaults(&at(200.0))
);

#[test]
fn sim_uniforms_defaults_dt_macro() {
    check_dt_macro(&dt_macro_for);
}

negative_control!(
    sim_uniforms_defaults_dt_macro,
    "T/65535 rounded to nearest, never raised, gives 65536 steps at T = 65.538",
    expected = "not raised one ulp",
    check_dt_macro(&|t: f64| (1e-3f64).max(t / 65535.0))
);

// ── horizon_refusal (REQ-PAY-037) ────────────────────────────────────────────────────────────────────────────────

/// `check` refuses `(T, dt_macro) = (64, 2⁻¹⁰)`, exactly 65536 macro-steps, naming them, and accepts
/// `(65535·2⁻¹⁰, 2⁻¹⁰)`, exactly 65535; `launch` is called only for the accepted one.
fn check_refuses_65536(check: &Check) {
    let dt = 1.0 / 1024.0;
    let over = SimUniforms {
        t_horizon: 64.0,
        dt_macro: dt,
        ..SimUniforms::default()
    };
    match check(&over) {
        Err(DispatchError::HorizonSteps { steps, .. }) => {
            assert_eq!(steps, 65536.0, "the refusal's step count")
        }
        other => panic!("(T, dt_macro) = (64, 2⁻¹⁰), 65536 steps, is not refused: {other:?}"),
    }
    let edge = SimUniforms {
        t_horizon: 65535.0 * dt,
        ..over
    };
    assert_eq!(check(&edge), Ok(65535), "65535 steps are refused");
}

/// `uniforms_of` gives the kernel's loop values for a validated sim key; the run at `T` = 0.4 and 1, `bounded` at the
/// horizon, latches `t_end_step` at `horizon_steps`, at f64 and at f32.
fn check_t_end_latched(uniforms_of: &dyn Fn(&Validated) -> WrapperUniforms<f64>) {
    let ic64 = decode::decode::<Defaults, f64>(&Latent::new([0.0; 8])).ic;
    let ic32 = decode::decode::<Defaults, f32>(&Latent::new([0.0; 8])).ic;
    for (t, steps) in [(0.4, 400), (1.0, 1000)] {
        let v = validate(&at(t)).expect("an in-range horizon is accepted");
        assert_eq!(v.horizon_steps(), steps, "horizon_steps at T = {t}");
        let s64 = march_detecting::<Kdk, f64>(
            &ic64,
            &validation::drift::grid::<Kdk, _>(&uniforms_of(&v)),
            CollisionRadius::none(),
            false,
            u32::MAX,
        );
        let s32 = march_detecting::<Kdk, f32>(
            &ic32,
            &validation::drift::grid::<Kdk, _>(&v.wrapper_uniforms_f32()),
            CollisionRadius::none(),
            false,
            u32::MAX,
        );
        for (label, packed_a, times) in [
            ("f64", s64.packed_a, s64.times),
            ("f32", s32.packed_a, s32.times),
        ] {
            assert_eq!(
                sd_state(packed_a),
                STATE_BOUNDED,
                "{label} at T = {t}: not bounded"
            );
            assert_eq!(
                tm_t_end_step(times),
                v.horizon_steps(),
                "{label} at T = {t}: t_end_step is not the latched step count"
            );
        }
    }
}

#[test]
fn horizon_refusal() {
    check_refuses_65536(&real);
    let launched = Cell::new(0);
    let over = SimUniforms {
        t_horizon: 64.0,
        dt_macro: 1.0 / 1024.0,
        ..SimUniforms::default()
    };
    let refused = dispatch(&over, |_| launched.set(launched.get() + 1));
    assert!(refused.is_err(), "65536 steps dispatched");
    assert_eq!(launched.get(), 0, "a refused sim key launched");
    let accepted = dispatch(&SimUniforms::default(), |v| {
        launched.set(launched.get() + 1);
        v.horizon_steps()
    });
    assert_eq!(accepted, Ok(50000), "the default sim key's dispatch");
    assert_eq!(launched.get(), 1, "an accepted sim key launches once");
    let message = refused.unwrap_err().to_string();
    assert!(
        message.contains("65536 macro-steps is above 65535"),
        "the refusal's reason: {message}"
    );
}

negative_control!(
    horizon_refusal,
    "a dispatch without the step limit accepts 65536 steps",
    expected = "65536 steps, is not refused",
    check_refuses_65536(&|u: &SimUniforms| Ok(horizon_steps(u.t_horizon, u.dt_macro) as u32))
);

#[test]
fn horizon_refusal_t_end_step_latched() {
    check_t_end_latched(&Validated::wrapper_uniforms_f64);
}

negative_control!(
    horizon_refusal_t_end_step_latched,
    "a host that hands the kernel one step fewer than horizon_steps latches the wrong count",
    expected = "t_end_step is not the latched step count",
    check_t_end_latched(&|v: &Validated| WrapperUniforms {
        horizon_steps: v.horizon_steps() - 1,
        ..v.wrapper_uniforms_f64()
    })
);

/// `check` refuses `dt_macro` 0, negative or not finite, an escape window 0, negative or not finite, and a `T` not
/// finite, each with its own refusal.
fn check_other_refusals(check: &Check) {
    for dt in [0.0, -1e-3, f64::NAN, f64::INFINITY] {
        let u = SimUniforms {
            dt_macro: dt,
            ..SimUniforms::default()
        };
        assert!(
            matches!(check(&u), Err(DispatchError::DtMacro { .. })),
            "dt_macro {dt} is not refused as such: {:?}",
            check(&u)
        );
    }
    for w in [0.0, -0.4, f64::NAN, f64::INFINITY] {
        let u = SimUniforms {
            escape_window: w,
            ..SimUniforms::default()
        };
        assert!(
            matches!(check(&u), Err(DispatchError::EscapeWindow { .. })),
            "the escape window {w} is not refused as such: {:?}",
            check(&u)
        );
    }
    for t in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let u = SimUniforms {
            t_horizon: t,
            ..SimUniforms::default()
        };
        assert!(
            matches!(check(&u), Err(DispatchError::HorizonNotFinite { .. })),
            "T_horizon {t} is not refused as such: {:?}",
            check(&u)
        );
    }
    // The smallest window is accepted and is the floor: T at it is accepted.
    let w = f64::MIN_POSITIVE;
    let u = SimUniforms {
        escape_window: w,
        t_horizon: 1.0,
        ..SimUniforms::default()
    };
    assert_eq!(check(&u), Ok(1000), "a positive window is refused");
}

/// `check` holds `dt_macro` finite at f32 and its smallest substep, `dt_macro / N_max` at f32, a normal f32, on both
/// sides of each edge. Above `f32::MAX` it rounds to infinity at `2¹²⁸`. At the default `N_max = 64` the substep edge is
/// `2⁻¹²⁰`: one f32 below it the quotient, `2⁻¹²⁶ − 2⁻¹⁵⁰`, is a tie that rounds up to `f32::MIN_POSITIVE`, and two
/// below it is the largest subnormal, which Metal flushes to 0 (the horizon and window there are carried at the
/// macro-step's own size, so the step count is 1).
fn check_dt_macro_at_f32(check: &Check) {
    let large = |dt: f64| SimUniforms {
        dt_macro: dt,
        ..SimUniforms::default()
    };
    let small = |dt: f64| SimUniforms {
        dt_macro: dt,
        t_horizon: dt,
        escape_window: dt,
        ..SimUniforms::default()
    };
    let edge = 2f32.powi(-120);
    let one_below = edge.next_down();
    let two_below = one_below.next_down();
    let single_substep = |dt: f64| SimUniforms {
        n_max: 1,
        ..small(dt)
    };
    for (name, u) in [
        ("f64::MAX", large(f64::MAX)),
        ("2¹²⁸", large(2f64.powi(128))),
        ("2⁻¹⁵⁰", small(2f64.powi(-150))),
        ("2⁻¹⁴⁹", small(2f64.powi(-149))),
        (
            "the largest f32 subnormal at N_max = 1",
            single_substep(f64::from(f32::MIN_POSITIVE.next_down())),
        ),
        (
            "f32::MIN_POSITIVE at N_max = 64",
            small(f64::from(f32::MIN_POSITIVE)),
        ),
        ("two f32 below 2⁻¹²⁰", small(f64::from(two_below))),
    ] {
        assert!(
            matches!(check(&u), Err(DispatchError::DtMacro { .. })),
            "dt_macro {name} is not refused at f32: {:?}",
            check(&u)
        );
    }
    assert_eq!(check(&large(f64::from(f32::MAX))), Ok(1), "f32::MAX");
    assert_eq!(check(&small(f64::from(edge))), Ok(1), "2⁻¹²⁰");
    assert_eq!(check(&small(f64::from(one_below))), Ok(1), "one below");
    assert_eq!(
        check(&single_substep(f64::from(f32::MIN_POSITIVE))),
        Ok(1),
        "f32::MIN_POSITIVE at N_max = 1"
    );
}

/// The dispatch before the substep edge: `dt_macro` finite and positive at f32, and no more.
#[cfg(feature = "controls")]
fn positive_at_f32_only(u: &SimUniforms) -> Result<u32, DispatchError> {
    let rounded = u.dt_macro as f32;
    if !(rounded.is_finite() && rounded > 0.0) {
        return Err(DispatchError::DtMacro {
            dt_macro: u.dt_macro,
        });
    }
    Ok(horizon_steps(u.t_horizon, u.dt_macro) as u32)
}

#[test]
fn horizon_refusal_dt_macro_at_f32() {
    check_dt_macro_at_f32(&real);
    // What the kernel is handed at the accepted edges is the macro-step itself, finite, and normal once divided.
    let at_edge = |dt: f64, t: f64, w: f64| {
        let u = SimUniforms {
            dt_macro: dt,
            t_horizon: t,
            escape_window: w,
            ..SimUniforms::default()
        };
        validate(&u)
            .expect("the edge is accepted")
            .wrapper_uniforms_f32()
            .dt_macro
    };
    assert_eq!(at_edge(f64::from(f32::MAX), 50.0, 0.4), f32::MAX);
    let least = 2f64.powi(-120);
    let handed = at_edge(least, least, least);
    assert_eq!(handed, 2f32.powi(-120));
    assert_eq!(handed / 64.0, f32::MIN_POSITIVE);
}

negative_control!(
    horizon_refusal_dt_macro_at_f32,
    "a dispatch that checks dt_macro only at f64 hands the f32 kernel an infinite macro-step",
    expected = "dt_macro f64::MAX is not refused at f32",
    check_dt_macro_at_f32(&|u: &SimUniforms| {
        if !(u.dt_macro.is_finite() && u.dt_macro > 0.0) {
            return Err(DispatchError::DtMacro {
                dt_macro: u.dt_macro,
            });
        }
        Ok(horizon_steps(u.t_horizon, u.dt_macro) as u32)
    })
);

mod only_positive_at_f32 {
    use super::*;
    negative_control!(
        horizon_refusal_dt_macro_at_f32,
        "a dispatch that only keeps dt_macro above 0 at f32 hands Metal a subnormal, which it flushes to a step of 0",
        expected = "dt_macro 2⁻¹⁴⁹ is not refused at f32",
        check_dt_macro_at_f32(&positive_at_f32_only)
    );
}

mod macro_step_normal_only {
    use super::*;
    negative_control!(
        horizon_refusal_dt_macro_at_f32,
        "a dispatch that checks dt_macro and not its smallest substep hands Metal a substep it flushes to 0",
        expected = "dt_macro f32::MIN_POSITIVE at N_max = 64 is not refused at f32",
        check_dt_macro_at_f32(&|u: &SimUniforms| {
            if (u.dt_macro as f32) < f32::MIN_POSITIVE {
                return Err(DispatchError::DtMacro {
                    dt_macro: u.dt_macro,
                });
            }
            positive_at_f32_only(u)
        })
    );
}

#[test]
fn horizon_refusal_other_refusals() {
    check_other_refusals(&real);
}

negative_control!(
    horizon_refusal_other_refusals,
    "a dispatch that checks only the step count lets a zero dt_macro through to an infinite quotient",
    expected = "is not refused as such",
    check_other_refusals(&|u: &SimUniforms| {
        let steps = horizon_steps(u.t_horizon, u.dt_macro);
        if steps > 65535.0 {
            Err(DispatchError::HorizonSteps {
                t_horizon: u.t_horizon,
                dt_macro: u.dt_macro,
                steps,
            })
        } else {
            Ok(steps as u32)
        }
    })
);

/// `bound` accepts `horizon_steps × N_max` up to `2³² − 1` (`65535 × 65537`, and `(2³² − 1) × 1`), and refuses one
/// above (`65535 × 65538`, `(2³² − 1) × 2`, `2¹⁶ × 2¹⁶`).
fn check_total_substeps_bound(bound: &dyn Fn(u32, u32) -> Result<(), DispatchError>) {
    for (h, n) in [(65535, 65537), (u32::MAX, 1), (1, u32::MAX), (65535, 256)] {
        assert_eq!(bound(h, n), Ok(()), "{h} × {n} ≤ 2³² − 1 is refused");
    }
    for (h, n) in [(65535, 65538), (u32::MAX, 2), (65536, 65536)] {
        assert_eq!(
            bound(h, n),
            Err(DispatchError::TotalSubsteps {
                horizon_steps: h,
                n_max: n
            }),
            "{h} × {n} > 2³² − 1 is not refused"
        );
    }
}

#[test]
fn horizon_refusal_total_substeps_bound() {
    check_total_substeps_bound(&check_total_substeps);
    let message = check_total_substeps(65535, 65538).unwrap_err().to_string();
    assert!(
        message.contains("65535 × 65538"),
        "the refusal's reason: {message}"
    );
}

negative_control!(
    horizon_refusal_total_substeps_bound,
    "a bound on the wrapped u32 product accepts 2¹⁶ × 2¹⁶, which wraps to 0",
    expected = "is not refused",
    check_total_substeps_bound(&|h: u32, n: u32| {
        if h.wrapping_mul(n) == 0 && h != 0 && n != 0 {
            Ok(())
        } else {
            check_total_substeps(h, n)
        }
    })
);

/// `check` gives none's `M = Δ_sync / dt_step` blocks when `Δ_sync` is a whole multiple of `dt_step` and
/// `M × N_max` fits under the interval step cap (16384), and refuses otherwise.
fn check_none_interval_bound(check: &dyn Fn(f64, f64, u32) -> Result<u32, DispatchError>) {
    for (d, dt, n, m) in [
        (0.125, 0.001, 64, 125),
        (0.125, 0.001, 131, 125),
        (0.125, 0.125, 16384, 1),
        (0.1, 0.001, 1, 100),
    ] {
        assert_eq!(
            check(d, dt, n),
            Ok(m),
            "Δ_sync {d}, dt_step {dt}, N_max {n} is refused"
        );
    }
    for (d, dt, n) in [(0.125, 0.001, 132), (0.125, 0.125, 16385)] {
        assert!(
            matches!(check(d, dt, n), Err(DispatchError::NoneInterval { .. })),
            "Δ_sync {d}, dt_step {dt}, N_max {n} above the cap is not refused"
        );
    }
    for (d, dt) in [(0.125, 0.0003), (0.125, 0.25), (0.125, 0.0012)] {
        assert!(
            matches!(check(d, dt, 1), Err(DispatchError::NoneBlocks { .. })),
            "Δ_sync {d} not a whole multiple of dt_step {dt} is not refused"
        );
    }
}

#[test]
fn none_interval_refusal() {
    check_none_interval_bound(&check_none_interval);
}

negative_control!(
    none_interval_refusal,
    "a check that floors Δ_sync / dt_step accepts a Δ_sync that is not a whole multiple",
    expected = "is not refused",
    check_none_interval_bound(&|d: f64, dt: f64, n: u32| {
        let blocks = (d / dt).floor().max(1.0);
        check_none_interval(blocks * dt, dt, n)
    })
);

/// A carried length or threshold dispatch refuses with its own reason (physics review of PR #348, F2).
#[derive(Clone, Copy, Debug)]
enum Carried {
    RColl,
    Tau,
    RClose,
    EpsE,
    EpsL,
}

impl Carried {
    /// The default sim key with this value set to `x`.
    fn set(self, x: f64) -> SimUniforms {
        let d = SimUniforms::default();
        match self {
            Carried::RColl => SimUniforms { r_coll: x, ..d },
            Carried::Tau => SimUniforms { tau: x, ..d },
            Carried::RClose => SimUniforms { r_close: x, ..d },
            Carried::EpsE => SimUniforms { eps_e: x, ..d },
            Carried::EpsL => SimUniforms { eps_l: x, ..d },
        }
    }

    /// `u` with this value put back to its default: a dispatch blind to it, for the controls.
    #[cfg(feature = "controls")]
    fn blind(self, u: &SimUniforms) -> SimUniforms {
        let d = SimUniforms::default();
        match self {
            Carried::RColl => SimUniforms {
                r_coll: d.r_coll,
                ..*u
            },
            Carried::Tau => SimUniforms { tau: d.tau, ..*u },
            Carried::RClose => SimUniforms {
                r_close: d.r_close,
                ..*u
            },
            Carried::EpsE => SimUniforms {
                eps_e: d.eps_e,
                ..*u
            },
            Carried::EpsL => SimUniforms {
                eps_l: d.eps_l,
                ..*u
            },
        }
    }

    /// The values refused: a length not finite or negative; the settling threshold and the drift floors not finite
    /// and positive, so ±0 as well (physics review of PR #348, F3 and F4).
    fn refused(self) -> Vec<f64> {
        let mut out = vec![
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            -1e-3,
            -f64::from_bits(1),
        ];
        if matches!(self, Carried::Tau | Carried::EpsE | Carried::EpsL) {
            out.extend([0.0, -0.0]);
        }
        out
    }

    /// Whether `e` is this value's refusal.
    fn is_refusal(self, e: &DispatchError) -> bool {
        match self {
            Carried::RColl => matches!(e, DispatchError::CollisionRadius { .. }),
            Carried::Tau => matches!(e, DispatchError::EscapeThreshold { .. }),
            Carried::RClose => matches!(e, DispatchError::CloseDistance { .. }),
            Carried::EpsE => matches!(e, DispatchError::EnergyDriftFloor { .. }),
            Carried::EpsL => matches!(e, DispatchError::AngularMomentumDriftFloor { .. }),
        }
    }

    /// The name its refusal's reason gives.
    fn name(self) -> &'static str {
        match self {
            Carried::RColl => "r_coll",
            Carried::Tau => "tau",
            Carried::RClose => "r_close",
            Carried::EpsE => "eps_E",
            Carried::EpsL => "eps_L",
        }
    }
}

/// `check` refuses each of `value`'s refused values with its own refusal, whose reason names it, and accepts the
/// least positive value.
fn check_carried_refused(check: &Check, value: Carried) {
    let name = value.name();
    for x in value.refused() {
        let got = check(&value.set(x));
        assert!(
            matches!(&got, Err(e) if value.is_refusal(e)),
            "{name} {x} is not refused as such: {got:?}"
        );
        let message = got.unwrap_err().to_string();
        assert!(
            message.starts_with(&format!("{name} {x} is refused")),
            "{name} {x}'s refusal gives no reason: {message}"
        );
    }
    let x = f64::from_bits(1);
    assert_eq!(check(&value.set(x)), Ok(50000), "{name} {x} is refused");
}

#[test]
fn horizon_refusal_r_coll_refused() {
    check_carried_refused(&real, Carried::RColl);
}

negative_control!(
    horizon_refusal_r_coll_refused,
    "a dispatch blind to r_coll accepts NaN, which silently turns collisions off",
    expected = "is not refused as such",
    check_carried_refused(
        &|u: &SimUniforms| real(&Carried::RColl.blind(u)),
        Carried::RColl
    )
);

/// `check` accepts `r_coll = 0`: Part 7's "refuses to regularise" is a valid setting.
fn check_r_coll_zero_accepted(check: &Check) {
    let u = Carried::RColl.set(0.0);
    assert_eq!(check(&u), Ok(50000), "r_coll 0 is refused");
}

#[test]
fn horizon_refusal_r_coll_zero_accepted() {
    check_r_coll_zero_accepted(&real);
}

negative_control!(
    horizon_refusal_r_coll_zero_accepted,
    "a dispatch that refuses r_coll = 0 refuses Part 7's \"refuses to regularise\"",
    expected = "r_coll 0 is refused",
    check_r_coll_zero_accepted(&|u: &SimUniforms| {
        if u.r_coll == 0.0 {
            Err(DispatchError::CollisionRadius { r_coll: u.r_coll })
        } else {
            real(u)
        }
    })
);

#[test]
fn horizon_refusal_tau_refused() {
    check_carried_refused(&real, Carried::Tau);
}

negative_control!(
    horizon_refusal_tau_refused,
    "a dispatch blind to tau accepts NaN, which silently turns escape off",
    expected = "is not refused as such",
    check_carried_refused(
        &|u: &SimUniforms| real(&Carried::Tau.blind(u)),
        Carried::Tau
    )
);

#[test]
fn horizon_refusal_r_close_refused() {
    check_carried_refused(&real, Carried::RClose);
}

negative_control!(
    horizon_refusal_r_close_refused,
    "a dispatch blind to r_close accepts NaN, which counts no close encounter",
    expected = "is not refused as such",
    check_carried_refused(
        &|u: &SimUniforms| real(&Carried::RClose.blind(u)),
        Carried::RClose
    )
);

#[test]
fn horizon_refusal_eps_e_refused() {
    check_carried_refused(&real, Carried::EpsE);
}

negative_control!(
    horizon_refusal_eps_e_refused,
    "a dispatch blind to eps_E accepts a NaN energy drift floor",
    expected = "is not refused as such",
    check_carried_refused(
        &|u: &SimUniforms| real(&Carried::EpsE.blind(u)),
        Carried::EpsE
    )
);

#[test]
fn horizon_refusal_eps_l_refused() {
    check_carried_refused(&real, Carried::EpsL);
}

negative_control!(
    horizon_refusal_eps_l_refused,
    "a dispatch blind to eps_L accepts a NaN angular momentum drift floor",
    expected = "is not refused as such",
    check_carried_refused(
        &|u: &SimUniforms| real(&Carried::EpsL.blind(u)),
        Carried::EpsL
    )
);

/// `check` refuses `value` set to `x` with its own refusal, whose reason names it, and accepts the least positive
/// value: one edge of a threshold or floor that must be positive (physics review of PR #348, F3 and F4).
fn check_carried_refused_at(check: &Check, value: Carried, x: f64) {
    let name = value.name();
    let got = check(&value.set(x));
    assert!(
        matches!(&got, Err(e) if value.is_refusal(e)),
        "{name} {x} is not refused as such: {got:?}"
    );
    let message = got.unwrap_err().to_string();
    assert!(
        message.starts_with(&format!("{name} {x} is refused")),
        "{name} {x}'s refusal gives no reason: {message}"
    );
    let least = f64::from_bits(1);
    assert_eq!(
        check(&value.set(least)),
        Ok(50000),
        "{name} {least} is refused"
    );
}

/// A dispatch blind to `value` exactly where it carries `x`'s bits: the rule that accepts that one edge, for the
/// controls.
#[cfg(feature = "controls")]
fn blind_at(value: Carried, x: f64) -> impl Fn(&SimUniforms) -> Result<u32, DispatchError> {
    move |u: &SimUniforms| {
        let carried = match value {
            Carried::RColl => u.r_coll,
            Carried::Tau => u.tau,
            Carried::RClose => u.r_close,
            Carried::EpsE => u.eps_e,
            Carried::EpsL => u.eps_l,
        };
        if carried.to_bits() == x.to_bits() {
            real(&value.blind(u))
        } else {
            real(u)
        }
    }
}

/// One edge test and its control: `value` at `x` refused, a dispatch blind to it there failing.
macro_rules! carried_edge {
    ($test:ident, $value:expr, $x:expr, $why:literal, expected = $expected:literal) => {
        #[test]
        fn $test() {
            check_carried_refused_at(&real, $value, $x);
        }

        negative_control!(
            $test,
            $why,
            expected = $expected,
            check_carried_refused_at(&blind_at($value, $x), $value, $x)
        );
    };
}

carried_edge!(
    horizon_refusal_tau_zero_refused,
    Carried::Tau,
    0.0,
    "a dispatch that accepts tau = 0 never fires the strict escape test |Δn̂| < tau",
    expected = "tau 0 is not refused as such"
);

carried_edge!(
    horizon_refusal_tau_negative_zero_refused,
    Carried::Tau,
    -0.0,
    "a dispatch that accepts tau = -0 never fires the strict escape test |Δn̂| < tau",
    expected = "tau -0 is not refused as such"
);

carried_edge!(
    horizon_refusal_eps_e_zero_refused,
    Carried::EpsE,
    0.0,
    "a dispatch that accepts eps_E = 0 gives a 0/0 energy drift at E₀ = 0",
    expected = "eps_E 0 is not refused as such"
);

carried_edge!(
    horizon_refusal_eps_e_negative_zero_refused,
    Carried::EpsE,
    -0.0,
    "a dispatch that accepts eps_E = -0 gives a 0/0 energy drift at E₀ = 0",
    expected = "eps_E -0 is not refused as such"
);

carried_edge!(
    horizon_refusal_eps_e_negative_refused,
    Carried::EpsE,
    -1e-6,
    "a dispatch that accepts a negative eps_E gives a 0/0 energy drift at E₀ = 0",
    expected = "eps_E -0.000001 is not refused as such"
);

carried_edge!(
    horizon_refusal_eps_l_zero_refused,
    Carried::EpsL,
    0.0,
    "a dispatch that accepts eps_L = 0 gives a 0/0 angular momentum drift at L₀ = 0",
    expected = "eps_L 0 is not refused as such"
);

carried_edge!(
    horizon_refusal_eps_l_negative_zero_refused,
    Carried::EpsL,
    -0.0,
    "a dispatch that accepts eps_L = -0 gives a 0/0 angular momentum drift at L₀ = 0",
    expected = "eps_L -0 is not refused as such"
);

carried_edge!(
    horizon_refusal_eps_l_negative_refused,
    Carried::EpsL,
    -1e-6,
    "a dispatch that accepts a negative eps_L gives a 0/0 angular momentum drift at L₀ = 0",
    expected = "eps_L -0.000001 is not refused as such"
);

// ── collision_softening_defaults (REQ-SYS-018) ───────────────────────────────────────────────────────────────────

/// The default `u` has `r_coll` nonzero and `epsilon` 0, untagged; each field is one number, constant across the
/// dispatch (fixed at `t = 0`), and there is none other, so no co-moving option; `epsilon > 0` is tagged `softened`
/// in the provenance and on the sim key, whose bytes then differ from the unsoftened run's.
fn check_collision_softening(u: &SimUniforms) {
    // Every field, by name: a field added to `SimUniforms` (a co-moving flag or rate among them) fails to compile here.
    let SimUniforms {
        t_horizon: _,
        dt_macro: _,
        n_max: _,
        r_sub: _,
        gamma_sub: _,
        r_coll,
        tau: _,
        escape_window: _,
        delta_sync: _,
        r_close: _,
        eps_e: _,
        eps_l: _,
        g: _,
        m_total: _,
        epsilon,
        n_renorm: _,
        delta0: _,
        thresholds: _,
        stop_on_escape: _,
    } = *u;
    assert!(r_coll > 0.0, "r_coll is {r_coll}, not nonzero by default");
    assert_eq!(
        epsilon.to_bits(),
        0.0f64.to_bits(),
        "epsilon is {epsilon}, not 0 by default"
    );
    assert_eq!(
        u.softening(),
        Softening::Unsoftened,
        "the default run is tagged softened"
    );
    assert_eq!(
        u.softening().tag(),
        None,
        "the default run carries a provenance tag"
    );
    let plain = u.sim_key_bytes();
    assert_eq!(
        plain.len(),
        1 + 2 * 8 + 4 + 12 * 8 + 1 + 1 + 1 + 1,
        "the sim key's bytes"
    );
    assert_eq!(
        plain[0],
        engine::contract::sim_uniforms::SIM_KEY_VERSION,
        "the sim key's version byte"
    );
    // The stop option (escape-live-label) is on the sim key: off by default, its byte before the softening tag.
    assert!(
        !u.stop_on_escape,
        "the escape label stops the march by default"
    );
    let stopping = SimUniforms {
        stop_on_escape: true,
        ..*u
    }
    .sim_key_bytes();
    assert_ne!(stopping, plain, "the stop option is off the sim key");
    assert_eq!(stopping.len(), plain.len(), "the stop option's byte");
    assert_eq!(plain.last(), Some(&0), "the unsoftened run's sim-key tag");
    for eps in [1e-3, f64::MIN_POSITIVE] {
        let soft = SimUniforms { epsilon: eps, ..*u };
        assert_eq!(
            soft.softening(),
            Softening::Softened,
            "epsilon {eps} is not tagged"
        );
        assert_eq!(
            soft.softening().tag(),
            Some("softened"),
            "epsilon {eps}'s provenance tag"
        );
        let key = soft.sim_key_bytes();
        assert_eq!(key.last(), Some(&1), "epsilon {eps}'s sim-key tag");
        assert_ne!(key, plain, "epsilon {eps} pools with the unsoftened run");
    }
    // The table is derived, so it adds nothing to the sim key (R-502); every carried value does.
    let other_table = SimUniforms {
        thresholds: pack(&[0; NSUB_TABLE_MAX]),
        ..*u
    };
    assert_eq!(
        other_table.sim_key_bytes(),
        plain,
        "the table is on the sim key"
    );
    let with_benettin = SimUniforms {
        n_renorm: Some(8),
        delta0: Some(1e-8),
        ..*u
    };
    let key = with_benettin.sim_key_bytes();
    assert_eq!(key.len(), plain.len() + 4 + 8, "n_renorm's and δ₀'s bytes");
    assert_ne!(key, plain, "n_renorm and δ₀ are off the sim key");
}

#[test]
fn collision_softening_defaults() {
    check_collision_softening(&SimUniforms::default());
}

negative_control!(
    collision_softening_defaults,
    "a softened default is not REQ-SYS-018's",
    expected = "not 0 by default",
    check_collision_softening(&SimUniforms {
        epsilon: 1e-3,
        ..SimUniforms::default()
    })
);

/// `check` refuses every `epsilon` other than 0, positive, negative, NaN and ±∞, each as [`DispatchError::Softening`]
/// with its reason: no force law takes `epsilon`, so a run with one would come back Newtonian under the
/// `softened` tag. `epsilon = 0` is accepted.
fn check_epsilon_refused(check: &Check) {
    let neg_least = -f64::from_bits(1);
    for eps in [
        1e-3,
        f64::MIN_POSITIVE,
        f64::from_bits(1),
        -1e-3,
        neg_least,
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
    ] {
        let u = SimUniforms {
            epsilon: eps,
            ..SimUniforms::default()
        };
        let got = check(&u);
        assert!(
            matches!(got, Err(DispatchError::Softening { .. })),
            "epsilon {eps} is not refused as such: {got:?}"
        );
        let message = got.unwrap_err().to_string();
        assert!(
            message.contains("softened gravity is not built"),
            "epsilon {eps}'s refusal gives no reason: {message}"
        );
    }
    assert_eq!(
        check(&SimUniforms::default()),
        Ok(50000),
        "epsilon 0 is refused"
    );
}

#[test]
fn collision_softening_defaults_nonzero_epsilon_refused() {
    check_epsilon_refused(&real);
}

negative_control!(
    collision_softening_defaults_nonzero_epsilon_refused,
    "a dispatch blind to epsilon accepts epsilon > 0, a softened tag on Newtonian results",
    expected = "is not refused as such",
    check_epsilon_refused(&|u: &SimUniforms| real(&SimUniforms { epsilon: 0.0, ..*u }))
);

/// Each sim-key value moves the sim key's bytes: a change to any field but the table changes them.
#[test]
fn collision_softening_defaults_every_value_on_the_sim_key() {
    check_every_value_keyed(&SimUniforms::sim_key_bytes);
}

/// The defaults with each carried value changed in turn, named.
pub(crate) fn every_value_changed() -> [(&'static str, SimUniforms); 17] {
    let d = SimUniforms::default();
    [
        (
            "t_horizon",
            SimUniforms {
                t_horizon: 49.0,
                ..d
            },
        ),
        (
            "dt_macro",
            SimUniforms {
                dt_macro: 2e-3,
                ..d
            },
        ),
        ("n_max", SimUniforms { n_max: 65, ..d }),
        ("r_sub", SimUniforms { r_sub: 0.06, ..d }),
        (
            "gamma_sub",
            SimUniforms {
                gamma_sub: 1.6,
                ..d
            },
        ),
        ("r_coll", SimUniforms { r_coll: 2e-3, ..d }),
        ("tau", SimUniforms { tau: 2e-3, ..d }),
        (
            "escape_window",
            SimUniforms {
                escape_window: 0.5,
                ..d
            },
        ),
        (
            "delta_sync",
            SimUniforms {
                delta_sync: 0.1,
                ..d
            },
        ),
        ("r_close", SimUniforms { r_close: 0.02, ..d }),
        ("eps_e", SimUniforms { eps_e: 2e-6, ..d }),
        ("eps_l", SimUniforms { eps_l: 2e-6, ..d }),
        ("g", SimUniforms { g: 2.0, ..d }),
        ("m_total", SimUniforms { m_total: 2.0, ..d }),
        ("epsilon", SimUniforms { epsilon: 1e-3, ..d }),
        (
            "n_renorm",
            SimUniforms {
                n_renorm: Some(8),
                ..d
            },
        ),
        (
            "delta0",
            SimUniforms {
                delta0: Some(1e-8),
                ..d
            },
        ),
    ]
}

/// `key_of` changes for a change to each carried value.
fn check_every_value_keyed(key_of: &dyn Fn(&SimUniforms) -> Vec<u8>) {
    let base = key_of(&SimUniforms::default());
    for (name, u) in every_value_changed() {
        assert_ne!(key_of(&u), base, "{name} is off the sim key");
    }
}

negative_control!(
    collision_softening_defaults_every_value_on_the_sim_key,
    "a sim key of the horizon alone misses the rest",
    expected = "is off the sim key",
    check_every_value_keyed(&|u: &SimUniforms| u.t_horizon.to_bits().to_be_bytes().to_vec())
);

// ── units_refusal (REQ-SYS-096; R-668) ───────────────────────────────────────────────────────────────────────────

/// Dispatch itself, holding that it launches once for an accepted sim key and never for a refused one.
fn launched(u: &SimUniforms) -> Result<u32, DispatchError> {
    let launches = Cell::new(0);
    let got = dispatch(u, |v| {
        launches.set(launches.get() + 1);
        v.horizon_steps()
    });
    assert_eq!(
        launches.get(),
        u32::from(got.is_ok()),
        "dispatch launched {} times for {got:?}",
        launches.get()
    );
    got
}

/// A unit `SimUniforms` carries.
#[derive(Clone, Copy)]
enum Unit {
    G,
    MTotal,
}

impl Unit {
    /// The default sim key with this unit at `x`.
    fn set(self, x: f64) -> SimUniforms {
        let d = SimUniforms::default();
        match self {
            Unit::G => SimUniforms { g: x, ..d },
            Unit::MTotal => SimUniforms { m_total: x, ..d },
        }
    }

    /// The value `e` carries, if `e` is this unit's refusal.
    fn carried(self, e: &DispatchError) -> Option<f64> {
        match (self, *e) {
            (Unit::G, DispatchError::GravitationalConstant { g }) => Some(g),
            (Unit::MTotal, DispatchError::TotalMass { m_total }) => Some(m_total),
            _ => None,
        }
    }

    /// The name its refusal's reason gives.
    fn name(self) -> &'static str {
        match self {
            Unit::G => "g",
            Unit::MTotal => "m_total",
        }
    }
}

/// `check` refuses `unit` at 2, ±0, −1, the nearest f64 on either side of 1, NaN and ±∞, each with its own refusal
/// carrying the value bit for bit, and a reason naming the field, the value and why.
fn check_unit_refused(check: &Check, unit: Unit) {
    let name = unit.name();
    let one = 1.0_f64;
    for x in [
        2.0,
        0.0,
        -0.0,
        -1.0,
        one.next_down(),
        one.next_up(),
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
    ] {
        let got = check(&unit.set(x));
        let carried = got.as_ref().err().and_then(|e| unit.carried(e));
        assert_eq!(
            carried.map(f64::to_bits),
            Some(x.to_bits()),
            "{name} {x} is not refused as such: {got:?}"
        );
        let message = got.unwrap_err().to_string();
        assert!(
            message.starts_with(&format!("{name} {x} is refused: the kernel runs only at")),
            "{name} {x}'s refusal gives no reason: {message}"
        );
    }
}

#[test]
fn units_refusal_g() {
    check_unit_refused(&launched, Unit::G);
}

negative_control!(
    units_refusal_g,
    "a check_carried that skips g accepts a G = 1 run keyed under another g",
    expected = "is not refused as such",
    check_unit_refused(
        &|u: &SimUniforms| launched(&SimUniforms { g: 1.0, ..*u }),
        Unit::G
    )
);

#[test]
fn units_refusal_m_total() {
    check_unit_refused(&launched, Unit::MTotal);
}

negative_control!(
    units_refusal_m_total,
    "a check_carried that skips m_total accepts an M = 1 run keyed under another m_total",
    expected = "is not refused as such",
    check_unit_refused(
        &|u: &SimUniforms| launched(&SimUniforms { m_total: 1.0, ..*u }),
        Unit::MTotal
    )
);

/// `check` dispatches `g = m_total = 1`.
fn check_units_of_one_dispatch(check: &Check) {
    let u = SimUniforms {
        g: 1.0,
        m_total: 1.0,
        ..SimUniforms::default()
    };
    assert_eq!(check(&u), Ok(50000), "g = m_total = 1 does not dispatch");
}

#[test]
fn units_refusal_one_dispatches() {
    check_units_of_one_dispatch(&launched);
}

negative_control!(
    units_refusal_one_dispatches,
    "a dispatch that refuses every g refuses the one it runs at",
    expected = "g = m_total = 1 does not dispatch",
    check_units_of_one_dispatch(
        &|u: &SimUniforms| Err(DispatchError::GravitationalConstant { g: u.g })
    )
);

/// `check` keeps the module note's order: the softening length, and before it the horizon, ahead of `g`, and `g` ahead
/// of `m_total`.
fn check_units_order(check: &Check) {
    let both = SimUniforms {
        g: 2.0,
        m_total: 3.0,
        ..SimUniforms::default()
    };
    assert_eq!(
        check(&both),
        Err(DispatchError::GravitationalConstant { g: 2.0 }),
        "g is not refused ahead of m_total"
    );
    let softened = SimUniforms {
        epsilon: 1e-3,
        ..both
    };
    assert_eq!(
        check(&softened),
        Err(DispatchError::Softening { epsilon: 1e-3 }),
        "epsilon is not refused ahead of g"
    );
    let long = SimUniforms {
        t_horizon: 1000.0,
        ..both
    };
    assert_eq!(
        check(&long),
        Err(DispatchError::HorizonAboveCap { t_horizon: 1000.0 }),
        "the horizon is not refused ahead of g"
    );
}

#[test]
fn units_refusal_order() {
    check_units_order(&launched);
}

negative_control!(
    units_refusal_order,
    "a dispatch that checks m_total first gives a refusal out of the note's order",
    expected = "g is not refused ahead of m_total",
    check_units_order(&|u: &SimUniforms| if u.m_total == 1.0 {
        launched(u)
    } else {
        Err(DispatchError::TotalMass { m_total: u.m_total })
    })
);

/// The sim key keeps `g = 2` and `m_total = 2` apart from the default without dispatching them: each still moves it.
#[cfg(feature = "controls")]
mod units_refusal_sim_key_g {
    use super::*;

    negative_control!(
        collision_softening_defaults_every_value_on_the_sim_key,
        "a sim key blind to g, once dispatch refuses every other g",
        expected = "g is off the sim key",
        check_every_value_keyed(&|u: &SimUniforms| SimUniforms { g: 1.0, ..*u }.sim_key_bytes())
    );
}

/// As the sim-key test above, its control blind to `m_total`.
#[cfg(feature = "controls")]
mod units_refusal_sim_key_m_total {
    use super::*;

    negative_control!(
        collision_softening_defaults_every_value_on_the_sim_key,
        "a sim key blind to m_total, once dispatch refuses every other m_total",
        expected = "m_total is off the sim key",
        check_every_value_keyed(
            &|u: &SimUniforms| SimUniforms { m_total: 1.0, ..*u }.sim_key_bytes()
        )
    );
}

// ── sim_uniforms_nsub_table (REQ-INT-028, in part; R-502) ────────────────────────────────────────────────────────

/// `u`'s table is the host generator's for its `r_sub`, `gamma_sub` and `N_max`, bit for bit.
fn check_table_is_generators(u: &SimUniforms) {
    let law = NsubConfig {
        r_sub: u.r_sub,
        gamma_sub: u.gamma_sub,
        n_max: u.n_max,
    };
    let generated = threshold_bits(&law).expect("the config generates");
    assert_eq!(
        bits(&u.thresholds),
        generated,
        "the table SimUniforms carries is not the generator's for {law:?}"
    );
}

/// A non-default config: `r_sub`, `gamma_sub` and `N_max` each changed, `N_max` not a power of two.
const CHANGED: NsubConfig = NsubConfig {
    r_sub: 0.08,
    gamma_sub: 2.0,
    n_max: 100,
};

#[test]
fn sim_uniforms_nsub_table() {
    let u = SimUniforms::default()
        .with_substep_law(CHANGED.r_sub, CHANGED.gamma_sub, CHANGED.n_max)
        .expect("the changed config generates");
    assert_eq!(u.substep_law(), CHANGED, "the law carried");
    check_table_is_generators(&u);
    assert_ne!(
        bits(&u.thresholds),
        DEFAULT_THRESHOLD_BITS,
        "the changed table is the default's"
    );
    assert_eq!(real(&u), Ok(50000), "the changed config is refused");
    let v = validate(&u).expect("the changed config is accepted");
    assert_eq!(
        v.uniforms(),
        &u,
        "the validated sim key is not the one given"
    );
    check_table_is_generators(&SimUniforms::default());

    // N_max = L_max is accepted; L_max + 1 is the generator's refusal, from the builder and from dispatch.
    let l_max = NSUB_TABLE_MAX as u32;
    let top = SimUniforms::default()
        .with_substep_law(CHANGED.r_sub, CHANGED.gamma_sub, l_max)
        .expect("N_max = L_max generates");
    assert_eq!(real(&top), Ok(50000), "N_max = L_max is refused");
    let refusal = NsubTableError::NMaxAboveTable { n_max: l_max + 1 };
    assert_eq!(
        SimUniforms::default().with_substep_law(CHANGED.r_sub, CHANGED.gamma_sub, l_max + 1),
        Err(refusal),
        "the builder at N_max = L_max + 1"
    );
    let over = SimUniforms {
        n_max: l_max + 1,
        ..top
    };
    let launched = Cell::new(0);
    let result = dispatch(&over, |_| launched.set(launched.get() + 1));
    assert_eq!(
        result,
        Err(DispatchError::Nsub(refusal)),
        "dispatch at N_max = L_max + 1"
    );
    assert_eq!(launched.get(), 0, "a refused sim key launched");
    assert_eq!(
        result.unwrap_err().to_string(),
        refusal.to_string(),
        "the generator's reason"
    );
    assert_eq!(
        real(&SimUniforms { n_max: 0, ..top }),
        Err(DispatchError::Nsub(NsubTableError::NMaxBelowOne)),
        "dispatch at N_max = 0"
    );

    // A table left from another config is refused at dispatch.
    let stale = SimUniforms {
        thresholds: pack(&DEFAULT_THRESHOLD_BITS),
        ..u
    };
    assert_eq!(
        real(&stale),
        Err(DispatchError::StaleThresholds),
        "a stale table is dispatched"
    );
}

negative_control!(
    sim_uniforms_nsub_table,
    "a SimUniforms with the default table under the changed config is not the generator's",
    expected = "is not the generator's for",
    check_table_is_generators(&SimUniforms {
        r_sub: CHANGED.r_sub,
        gamma_sub: CHANGED.gamma_sub,
        n_max: CHANGED.n_max,
        ..SimUniforms::default()
    })
);

// ── horizon_default (REQ-INT-081) ────────────────────────────────────────────────────────────────────────────────

/// `check` accepts the default horizon, 50 at `10⁻³` (50000 steps), `T = 200` at `200/65535` (65535 steps), and
/// `T = 10`, 0.5 and 0.4 at `10⁻³`.
fn check_horizon_lowered(check: &Check) {
    let d = SimUniforms::default();
    assert_eq!(
        (d.t_horizon, d.dt_macro),
        (50.0, 1e-3),
        "the default horizon"
    );
    assert_eq!(check(&d), Ok(50000), "the default horizon's steps");
    let top = at(200.0);
    assert_eq!(top.dt_macro, 200.0 / 65535.0, "dt_macro at T = 200");
    assert_eq!(check(&top), Ok(65535), "T = 200's steps");
    for (t, steps) in [(10.0, 10000), (0.5, 500), (0.4, 400)] {
        let u = at(t);
        assert_eq!(u.dt_macro, 1e-3, "dt_macro at T = {t}");
        assert_eq!(
            check(&u),
            Ok(steps),
            "T = {t} is not accepted at {steps} steps"
        );
    }
}

/// `check` refuses no `T` in `[0.4, 200]` (a grid of 0.05, its ends and their neighbours inside, and both sides of
/// 65.535), and refuses 0.39, 0, −1 and the f64 just below 0.4 with R-610's reason, and the f64 just above 200.
fn check_horizon_floor(check: &Check) {
    let mut ts: Vec<f64> = (8..=4000).map(|k| f64::from(k) * 0.05).collect();
    ts.extend([
        0.4,
        0.4f64.next_up(),
        200.0,
        200f64.next_down(),
        65.535,
        65.535f64.next_up(),
        65.538,
    ]);
    for t in ts {
        let u = at(t);
        let steps = check(&u).unwrap_or_else(|e| panic!("T = {t} in [0.4, 200] is refused: {e}"));
        assert!((1..=65535).contains(&steps), "T = {t}: {steps} steps");
    }
    for t in [0.39, 0.0, -1.0, 0.4f64.next_down()] {
        match check(&at(t)) {
            Err(e @ DispatchError::HorizonBelowWindow { .. }) => {
                let reason = e.to_string();
                assert!(
                    reason.contains("below one closure window (0.4) the escape arm cannot fire"),
                    "T = {t}'s reason: {reason}"
                );
            }
            other => panic!("T = {t}, below one closure window, is not refused: {other:?}"),
        }
    }
    let over = 200f64.next_up();
    assert!(
        matches!(check(&at(over)), Err(DispatchError::HorizonAboveCap { .. })),
        "T = {over}, above the cap, is not refused: {:?}",
        check(&at(over))
    );
}

#[test]
fn horizon_default() {
    check_horizon_lowered(&real);
}

negative_control!(
    horizon_default,
    "a floor at 50, the range before R-575, refuses T = 10",
    expected = "T = 10 is not accepted",
    check_horizon_lowered(&|u: &SimUniforms| {
        if u.t_horizon < 50.0 {
            Err(DispatchError::HorizonBelowWindow {
                t_horizon: u.t_horizon,
                escape_window: 50.0,
            })
        } else {
            real(u)
        }
    })
);

#[test]
fn horizon_default_floor_is_one_window() {
    check_horizon_floor(&real);
}

negative_control!(
    horizon_default_floor_is_one_window,
    "the interim range (0, 200], R-575's, accepts 0.39",
    expected = "T = 0.39, below one closure window, is not refused",
    check_horizon_floor(&|u: &SimUniforms| {
        if u.t_horizon > 0.0 && u.t_horizon < 0.4 {
            Ok(horizon_steps(u.t_horizon, u.dt_macro) as u32)
        } else {
            real(u)
        }
    })
);

/// Dispatch's defaults and limits on the sim uniforms.
/// - the default `SimUniforms` is integrator_contract Part 3's table, value by value as the statement
///   lists it, and `dt_macro = max(10⁻³, T/65535)`, `T/65535` above `T = 65.535`.
/// - dispatch refuses `⌈T/dt_macro⌉ = 65536` (and more), accepts 65535, launches nothing it refuses,
///   asserts `horizon_steps × N_max ≤ 2³² − 1` at its exact edge, and `t_end_step` of a sample run to the horizon is
///   the latched step count, 65535 included.
/// - `t_end_step` in bits 0–15 and `t_dmin_step` in bits 16–31, each bit in its own place, exact, and the
///   display fraction read through the dispatched `horizon_steps` uniform.
/// - `r_coll` nonzero and `epsilon` 0 by default; one fixed number each, no co-moving option; a run with
///   `epsilon` other than 0 never reads as an unsoftened one, in its tag or its sim key; and, until softened gravity
///   is defined and built, dispatch refuses every `epsilon > 0` with its reason and launches nothing.
/// - The physics review of PR #348: a NaN, infinite or negative `r_coll`, `tau` or `r_close`, or a non-finite
///   `eps_E` or `eps_L`, is refused through `dispatch` and launches nothing.
/// - `T_horizon ∈ [0.4, 200]` is accepted everywhere, swept densely and at its edges, with
///   `⌈T/dt_macro⌉ ≤ 65535`; below 0.4 is refused with the reason; above 200 is refused.
/// - The binding half of the table a changed-law `SimUniforms` carries realises that law's
///   `N_sub = clamp(⌈(r_sub/r_min)^γ_sub⌉, 1, N_max)`, and `N_max = L_max + 1` is refused, launching nothing.
mod dispatch_limits {
    use kernel::driver::advance::Lent;
    use kernel::driver::march::march_with;
    use std::cell::Cell;

    use engine::contract::sim_uniforms::{dt_macro_for, SimUniforms, Softening};
    use engine::dispatch::validate::{check_total_substeps, dispatch, validate, DispatchError};
    use kernel::decode::{self, Latent};
    use kernel::driver::march::WrapperUniforms;
    use kernel::driver::nsub_table::NsubTableError;
    use kernel::driver::substep::{n_sub, NsubThresholds};
    use kernel::generated::links::Defaults;
    use kernel::generated::nsub_thresholds::NSUB_TABLE_MAX;
    use kernel::occupant::kdk::Kdk;
    use kernel::payload::{
        pack_times, sd_state, set_t_dmin_step, set_t_end_step, tm_t_dmin_fraction, tm_t_dmin_step,
        tm_t_end_fraction, tm_t_end_step, STATE_BOUNDED,
    };
    use validation::negative_control;

    /// A dispatch rule under test: the accepted `horizon_steps`, or the refusal.
    type Rule = dyn Fn(&SimUniforms) -> Result<u32, DispatchError>;

    /// Dispatch's own rule.
    fn real(u: &SimUniforms) -> Result<u32, DispatchError> {
        validate(u).map(|v| v.horizon_steps())
    }

    /// The default sim key at the horizon `t`, as the settings would set it.
    fn at(t: f64) -> SimUniforms {
        SimUniforms::default().with_horizon(t)
    }

    /// A small deterministic generator (xorshift64*), so every sweep is the same on every run.
    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 >> 12;
            self.0 ^= self.0 << 25;
            self.0 ^= self.0 >> 27;
            self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
        }

        /// Uniform in `[lo, hi]`.
        fn uniform(&mut self, lo: f64, hi: f64) -> f64 {
            lo + (hi - lo) * ((self.next() >> 11) as f64 / (1u64 << 53) as f64)
        }
    }

    // ── Part 3's defaults ──────────────────────────────────────────────────────────────────────────────

    /// `u` holds the statement's values: `T_horizon` 50, `dt_macro` 10⁻³, `N_max` 64, `r_sub` 0.05, `gamma_sub` 1.5,
    /// `r_coll` set (nonzero), `tau` set, the 0.4 escape window, `r_close` 0.01, `eps_E` = `eps_L` = 10⁻⁶,
    /// `G` = `M_total` = 1, `epsilon` 0.
    fn check_part3_defaults(u: &SimUniforms) {
        let exact = [
            ("T_horizon", u.t_horizon, 50.0),
            ("dt_macro", u.dt_macro, 1e-3),
            ("r_sub", u.r_sub, 0.05),
            ("gamma_sub", u.gamma_sub, 1.5),
            ("escape window", u.escape_window, 0.4),
            ("r_close", u.r_close, 0.01),
            ("eps_E", u.eps_e, 1e-6),
            ("eps_L", u.eps_l, 1e-6),
            ("G", u.g, 1.0),
            ("M_total", u.m_total, 1.0),
            ("epsilon", u.epsilon, 0.0),
        ];
        for (name, got, want) in exact {
            let want: f64 = want;
            assert_eq!(
                got.to_bits(),
                want.to_bits(),
                "default {name} is {got}, Part 3 says {want}"
            );
        }
        assert_eq!(u.n_max, 64, "default N_max is {}, Part 3 says 64", u.n_max);
        assert!(
            u.r_coll.is_finite() && u.r_coll > 0.0,
            "default r_coll is {}, Part 3 says nonzero",
            u.r_coll
        );
        assert!(
            u.tau.is_finite() && u.tau > 0.0,
            "default tau is {}, not a settling threshold",
            u.tau
        );
        assert_eq!(
            real(u),
            Ok(50_000),
            "the default sim key is not dispatched at 50000 macro-steps"
        );
    }

    #[test]
    fn sim_uniforms_defaults_part3() {
        check_part3_defaults(&SimUniforms::default());
    }

    negative_control!(
        sim_uniforms_defaults_part3,
        "a default whose r_close is r_sub's 0.05 is not Part 3's",
        expected = "default r_close is 0.05",
        check_part3_defaults(&SimUniforms {
            r_close: 0.05,
            ..SimUniforms::default()
        })
    );

    /// `dt_of` gives `dt_macro` for `T` as 's `max(10⁻³, T/65535)`: exactly 10⁻³ at T = 0.4, 0.5, 10 and 50, exactly
    /// `200/65535` at T = 200, and `T/65535` above `T = 65.535`. Where the quotient is taken in f64 the macro-step may sit
    /// one ulp above the rounded quotient, no more, which is the least that keeps `⌈T/dt⌉ ≤ 65535` evaluable in f64
    /// ; never below it, which would give 65536 steps.
    fn check_dt_macro(dt_of: &dyn Fn(f64) -> f64) {
        for t in [0.4, 0.5, 10.0, 50.0, 65.0] {
            assert_eq!(dt_of(t), 1e-3, "dt_macro at T = {t} is not 10⁻³");
        }
        assert_eq!(
            dt_of(200.0),
            200.0 / 65535.0,
            "dt_macro at T = 200 is not 200/65535"
        );
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        for _ in 0..20_000 {
            let t = rng.uniform(65.6, 200.0);
            let q = t / 65535.0;
            let dt = dt_of(t);
            assert!(
                dt == q || dt == q.next_up(),
                "dt_macro at T = {t} is {dt}, not T/65535 = {q} (or its next f64 up)"
            );
        }
    }

    #[test]
    fn sim_uniforms_defaults_dt_macro_floor() {
        check_dt_macro(&dt_macro_for);
        check_dt_macro(&|t| at(t).dt_macro);
    }

    negative_control!(
        sim_uniforms_defaults_dt_macro_floor,
        "a macro-step without the 10⁻³ floor is T/65535 at every T",
        expected = "is not 10⁻³",
        check_dt_macro(&|t| t / 65535.0)
    );

    // ── the u16 limit and the latched t_end_step ───────────────────────────────────────────────────────

    /// `rule` refuses every `(T, dt_macro)` whose `⌈T/dt_macro⌉` is 65536 or more, with the typed horizon-steps refusal,
    /// and accepts 65535: binary-exact pairs (no rounding in the quotient) and a decimal `dt_macro`, each with `T` in the
    /// range, so only the step limit can refuse them.
    fn check_u16_limit(rule: &Rule) {
        let base = SimUniforms::default();
        let over = [
            (64.0, 1.0 / 1024.0),                    // 65536 exactly
            (16.0, 1.0 / 4096.0),                    // 65536 exactly
            (128.0, 1.0 / 1024.0),                   // 131072
            (65.5355, 1e-3),                         // ⌈65535.5⌉ = 65536
            (200.0, 1e-3),                           // 200000
            (65535.0 / 1024.0 + 1e-9, 1.0 / 1024.0), // a hair past 65535
        ];
        for (t, dt) in over {
            let u = SimUniforms {
                t_horizon: t,
                dt_macro: dt,
                ..base
            };
            assert!(
                matches!(rule(&u), Err(DispatchError::HorizonSteps { .. })),
                "(T, dt_macro) = ({t}, {dt}), ⌈T/dt⌉ = {}, is not refused at dispatch: {:?}",
                (t / dt).ceil(),
                rule(&u)
            );
        }
        let at_limit = [
            (65535.0 / 1024.0, 1.0 / 1024.0),
            (65535.0 / 4096.0, 1.0 / 4096.0),
        ];
        for (t, dt) in at_limit {
            let u = SimUniforms {
                t_horizon: t,
                dt_macro: dt,
                ..base
            };
            assert_eq!(
                rule(&u),
                Ok(65535),
                "65535 steps at ({t}, {dt}) are not accepted"
            );
        }
    }

    #[test]
    fn horizon_refusal_u16_limit() {
        check_u16_limit(&real);
    }

    negative_control!(
        horizon_refusal_u16_limit,
        "a dispatch that truncates the step count to u16 accepts 65536 steps as 0",
        expected = "is not refused at dispatch",
        check_u16_limit(&|u: &SimUniforms| Ok(((u.t_horizon / u.dt_macro).ceil() as u32) & 0xFFFF))
    );

    /// A refused sim key launches nothing; an accepted one launches once with its `horizon_steps`.
    fn check_refused_launches_nothing(rule_dispatch: &dyn Fn(&SimUniforms, &Cell<u32>) -> bool) {
        let launched = Cell::new(0);
        let over = SimUniforms {
            t_horizon: 64.0,
            dt_macro: 1.0 / 1024.0,
            ..SimUniforms::default()
        };
        let accepted = rule_dispatch(&over, &launched);
        assert!(
            !accepted && launched.get() == 0,
            "65536 steps launched {} time(s)",
            launched.get()
        );
        assert!(
            rule_dispatch(&SimUniforms::default(), &launched) && launched.get() == 1,
            "the default sim key did not launch once"
        );
    }

    #[test]
    fn horizon_refusal_launches_nothing() {
        check_refused_launches_nothing(&|u, launched| {
            dispatch(u, |_| launched.set(launched.get() + 1)).is_ok()
        });
    }

    negative_control!(
        horizon_refusal_launches_nothing,
        "a dispatch that launches before it validates launches a refused sim key",
        expected = "65536 steps launched 1 time(s)",
        check_refused_launches_nothing(&|u, launched| {
            launched.set(launched.get() + 1);
            validate(u).is_ok()
        })
    );

    /// `bound` holds `horizon_steps × N_max ≤ 2³² − 1` at its exact edge: `65535 × 65537 = 2³² − 1` passes, one more
    /// `N_max` and `65536 × 65536 = 2³²` (which wraps to 0 in u32) are refused, and the largest steps at `N_max = L_max`
    /// pass.
    fn check_joint_bound(bound: &dyn Fn(u32, u32) -> Result<(), DispatchError>) {
        assert_eq!(
            bound(65535, 65537),
            Ok(()),
            "65535 × 65537 = 2^32 − 1 is refused"
        );
        assert_eq!(
            bound(65535, NSUB_TABLE_MAX as u32),
            Ok(()),
            "65535 × L_max is refused"
        );
        for (h, n) in [(65535, 65538), (65536, 65536), (u32::MAX, 2), (2, u32::MAX)] {
            assert!(
                matches!(bound(h, n), Err(DispatchError::TotalSubsteps { .. })),
                "{h} × {n} > 2^32 − 1 is not refused: {:?}",
                bound(h, n)
            );
        }
    }

    #[test]
    fn horizon_refusal_joint_bound() {
        check_joint_bound(&check_total_substeps);
    }

    negative_control!(
        horizon_refusal_joint_bound,
        "a bound multiplied in wrapping u32 lets 65536 × 65536 through as 0",
        expected = "65536 × 65536 > 2^32 − 1 is not refused",
        check_joint_bound(&|h: u32, n: u32| {
            if h.wrapping_mul(n) == 0 && h != 0 && n != 0 {
                Ok(())
            } else {
                check_total_substeps(h, n)
            }
        })
    );

    /// `uniforms_of` gives the loop's values for `T`; the sample integrated to the horizon is `bounded` with
    /// `t_end_step` the latched `⌈T/dt_macro⌉`, and its `t_end_step / horizon_steps` reads 1, at T = 200 (65535, the top
    /// of the u16), T = 3.2105 (⌈3210.5⌉ = 3211) and the floor, T = 0.4 (400).
    /// A cadence that does nothing and never ends the march.
    struct NoTerminal;

    impl kernel::driver::advance::Cadence<f64> for NoTerminal {
        fn after_step(
            &mut self,
            _state: &mut kernel::occupant::State<f64>,
            _geom: &mut kernel::occupant::Geom<f64>,
        ) {
        }

        fn done(&self) -> bool {
            false
        }
    }

    fn check_latched(uniforms_of: &dyn Fn(f64) -> (u32, WrapperUniforms<f64>)) {
        let ic = decode::decode::<Defaults, f64>(&Latent::new([0.0; 8])).ic;
        for (t, want) in [(200.0, 65535u32), (3.2105, 3211), (0.4, 400)] {
            let (horizon_steps, wu) = uniforms_of(t);
            assert_eq!(horizon_steps, want, "horizon_steps at T = {t}");
            // A cadence with no terminal: the count alone ends the run. Under the loop's own, the escape detector ends
            // the T = 200 march first (the equal-mass start at rest falls to its centre, and KDK throws the bodies out).
            let s = march_with::<Kdk, f64, _>(
                &ic,
                &validation::drift::grid::<Kdk, _>(&wu),
                Lent(&mut NoTerminal),
            )
            .0;
            assert_eq!(sd_state(s.packed_a), STATE_BOUNDED, "T = {t}: not bounded");
            assert_eq!(
                tm_t_end_step(s.times),
                want,
                "T = {t}: t_end_step is not the latched step count"
            );
            assert_eq!(
                tm_t_end_fraction(s.times, horizon_steps),
                1.0,
                "T = {t}: a sample at the horizon does not read 1 of the horizon"
            );
        }
    }

    #[test]
    fn horizon_refusal_t_end_latched() {
        check_latched(&|t| {
            let v = validate(&at(t)).expect("an in-range horizon is accepted");
            (v.horizon_steps(), v.wrapper_uniforms_f64())
        });
    }

    negative_control!(
    horizon_refusal_t_end_latched,
    "a host that skipped the refusal at (64, 2⁻¹⁰) hands the kernel 65536 steps, which the u16 cannot latch",
    expected = "t_end_step is not the latched step count",
    check_latched(&|t| {
        let v = validate(&at(t)).expect("an in-range horizon is accepted");
        if t == 200.0 {
            let wu = WrapperUniforms {
                dt_macro: 1.0 / 1024.0,
                horizon_steps: 65536,
                ..v.wrapper_uniforms_f64()
            };
            (65535, wu)
        } else {
            (v.horizon_steps(), v.wrapper_uniforms_f64())
        }
    })
);

    // ── times as exact u16 step indices ────────────────────────────────────────────────────────────────

    /// `pack` puts each bit of `t_end_step` at bits 0–15 and of `t_dmin_step` at 16–31, nothing else, and the accessors and
    /// setters read and write each half without touching the other; the display fractions are the index over the
    /// `horizon_steps` uniform.
    fn check_times(pack: &dyn Fn(u32, u32) -> u32) {
        for i in 0..16 {
            let b = 1u32 << i;
            assert_eq!(pack(b, 0), b, "t_end_step bit {i} is not at bit {i}");
            assert_eq!(
                pack(0, b),
                b << 16,
                "t_dmin_step bit {i} is not at bit {}",
                16 + i
            );
        }
        let mut rng = Rng(0xD1B5_4A32_D192_ED03);
        for _ in 0..100_000 {
            let r = rng.next();
            let (end, dmin) = ((r & 0xFFFF) as u32, ((r >> 16) & 0xFFFF) as u32);
            let w = pack(end, dmin);
            assert_eq!(
                (tm_t_end_step(w), tm_t_dmin_step(w)),
                (end, dmin),
                "times {w:#010X} does not round-trip ({end}, {dmin})"
            );
            let other = ((r >> 32) & 0xFFFF) as u32;
            assert_eq!(
                tm_t_end_step(set_t_dmin_step(w, other)),
                end,
                "setting t_dmin_step moved t_end_step"
            );
            assert_eq!(
                tm_t_dmin_step(set_t_end_step(w, other)),
                dmin,
                "setting t_end_step moved t_dmin_step"
            );
            let h = 1 + ((r >> 48) as u32 % 65535);
            assert_eq!(
                (tm_t_end_fraction(w, h), tm_t_dmin_fraction(w, h)),
                (end as f32 / h as f32, dmin as f32 / h as f32),
                "times {w:#010X}: the display fractions are not the indices over horizon_steps {h}"
            );
        }
    }

    #[test]
    fn times_roundtrip() {
        check_times(&pack_times);
    }

    negative_control!(
        times_roundtrip,
        "a pack that swaps the halves puts t_end_step in the high bits",
        expected = "t_end_step bit 0 is not at bit 0",
        check_times(&|end: u32, dmin: u32| pack_times(dmin, end))
    );

    // ── collision and softening ────────────────────────────────────────────────────────────────────────

    /// Every field of `SimUniforms`, named, with no `..`: a co-moving switch or a time-dependent softening added to the
    /// struct stops this compiling. `epsilon` and `r_coll` are each one `f64`, fixed for the dispatch.
    fn every_field(epsilon: f64, r_coll: f64) -> SimUniforms {
        let d = SimUniforms::default();
        SimUniforms {
            t_horizon: d.t_horizon,
            dt_macro: d.dt_macro,
            n_max: d.n_max,
            r_sub: d.r_sub,
            gamma_sub: d.gamma_sub,
            r_coll,
            tau: d.tau,
            escape_window: d.escape_window,
            delta_sync: d.delta_sync,
            r_close: d.r_close,
            eps_e: d.eps_e,
            eps_l: d.eps_l,
            g: d.g,
            m_total: d.m_total,
            epsilon,
            n_renorm: d.n_renorm,
            delta0: d.delta0,
            thresholds: d.thresholds,
            stop_on_escape: d.stop_on_escape,
        }
    }

    /// `debug` (a `SimUniforms`' fields, as `Debug` names them) has no co-moving option.
    fn check_no_comoving(debug: &str) {
        let lower = debug.to_lowercase();
        for word in ["comoving", "co_moving", "co-moving"] {
            assert!(!lower.contains(word), "a co-moving option exists: {debug}");
        }
    }

    /// `r_coll` nonzero and `epsilon` 0 by default and unsoftened, untagged; every `epsilon > 0` (down to the least
    /// subnormal) is tagged in provenance, and its sim key differs from the unsoftened key and from another `epsilon`'s.
    /// Whether dispatch accepts such a key is `check_positive_epsilon_refused`'s: it refuses it.
    fn check_softening_tag(of: &dyn Fn(f64) -> SimUniforms) {
        let d = of(0.0);
        assert!(d.r_coll > 0.0, "r_coll is not nonzero by default");
        assert_eq!(d.epsilon, 0.0, "epsilon is not 0 by default");
        assert_eq!(
            d.softening(),
            Softening::Unsoftened,
            "the default run is softened"
        );
        assert_eq!(
            d.softening().tag(),
            None,
            "the default run carries a softening tag"
        );
        let base_key = d.sim_key_bytes();
        let mut keys = vec![base_key.clone()];
        for eps in [f64::from_bits(1), 1e-12, 1e-3, 0.05, 1.0] {
            let u = of(eps);
            assert_eq!(
                u.softening(),
                Softening::Softened,
                "epsilon = {eps:e} is not tagged softened"
            );
            assert!(
                u.softening().tag().is_some(),
                "epsilon = {eps:e} carries no provenance tag"
            );
            let key = u.sim_key_bytes();
            assert!(
                !keys.contains(&key),
                "epsilon = {eps:e} shares a sim key with another run"
            );
            keys.push(key);
        }
    }

    #[test]
    fn collision_softening_defaults_carry_no_comoving_field_and_the_tag() {
        check_no_comoving(&format!("{:?}", SimUniforms::default()));
        check_softening_tag(&|eps| every_field(eps, SimUniforms::default().r_coll));
    }

    negative_control!(
        collision_softening_defaults_carry_no_comoving_field_and_the_tag,
        "a tag that only fires at epsilon ≥ 10⁻⁶ pools the least softening with unsoftened runs",
        expected = "is not tagged softened",
        check_softening_tag(&|eps| every_field(if eps < 1e-6 { 0.0 } else { eps }, 1e-3))
    );

    #[test]
    fn collision_softening_no_comoving_control_input() {
        check_no_comoving("SimUniforms { t_horizon: 50.0, epsilon: 0.0 }");
    }

    negative_control!(
        collision_softening_no_comoving_control_input,
        "a SimUniforms with a co-moving switch is caught",
        expected = "a co-moving option exists",
        check_no_comoving("SimUniforms { epsilon: 0.0, epsilon_comoving: false }")
    );

    /// A softening length other than 0 that dispatch accepts is never tagged unsoftened: softened gravity is a different
    /// force law at any `epsilon` (dd_generation_root §3.7, "Open"), and a negative or non-number length is either not a
    /// length, to be refused, or a softening, to be tagged, but never an unsoftened run.
    fn check_nonzero_epsilon_never_unsoftened(judge: &Judge) {
        for eps in [-1e-3, -1.0, f64::NAN, f64::NEG_INFINITY] {
            let (accepted, tag) = judge(&every_field(eps, 1e-3));
            assert!(
            !accepted || tag == Softening::Softened,
            "epsilon = {eps} is dispatched tagged {tag:?}, pooled by its tag with epsilon = 0 runs"
        );
        }
    }

    /// A sim key's fate: whether dispatch accepts it, and its softening tag.
    type Judge = dyn Fn(&SimUniforms) -> (bool, Softening);

    #[test]
    fn collision_softening_nonzero_epsilon_never_unsoftened() {
        check_nonzero_epsilon_never_unsoftened(&|u| (validate(u).is_ok(), u.softening()));
    }

    negative_control!(
    collision_softening_nonzero_epsilon_never_unsoftened,
    "a dispatch that accepts every epsilon and tags only epsilon > 0 pools a negative one with epsilon = 0",
    expected = "pooled by its tag with epsilon = 0 runs",
    check_nonzero_epsilon_never_unsoftened(&|u| {
        let tag = if u.epsilon > 0.0 {
            Softening::Softened
        } else {
            Softening::Unsoftened
        };
        (true, tag)
    })
);

    /// The physics review of PR #348: no force law takes `epsilon` and the corpus defines no softened
    /// gravity, so `dispatch` refuses every `epsilon > 0` (down to the least subnormal) as a softening refusal carrying
    /// that `epsilon`, whose reason names `epsilon` and, and launches nothing; `epsilon = 0` launches once. A run
    /// dispatched with `epsilon > 0` would come back Newtonian under the `softened` tag.
    fn check_positive_epsilon_refused(rule_dispatch: &CountedDispatch) {
        let r_coll = SimUniforms::default().r_coll;
        for eps in [
            f64::from_bits(1),
            f64::MIN_POSITIVE,
            1e-12,
            1e-3,
            0.05,
            1.0,
            f64::MAX,
        ] {
            let launched = Cell::new(0);
            let got = rule_dispatch(&every_field(eps, r_coll), &launched);
            assert_eq!(
                launched.get(),
                0,
                "epsilon = {eps:e} is dispatched: {got:?}"
            );
            match got {
                Err(DispatchError::Softening { epsilon }) => {
                    assert_eq!(
                        epsilon.to_bits(),
                        eps.to_bits(),
                        "epsilon = {eps:e}'s refusal carries {epsilon:e}"
                    );
                    let reason = DispatchError::Softening { epsilon }.to_string();
                    assert!(
                        reason.contains("epsilon") && reason.contains("softened gravity"),
                        "epsilon = {eps:e}'s refusal gives no reason: {reason}"
                    );
                }
                other => panic!("epsilon = {eps:e} is not refused as a softening: {other:?}"),
            }
        }
        let launched = Cell::new(0);
        let got = rule_dispatch(&every_field(0.0, r_coll), &launched);
        assert!(
            got.is_ok() && launched.get() == 1,
            "epsilon = 0 did not launch once: {got:?}"
        );
    }

    /// A dispatch under test, counting its launches in the cell: `Ok` where it launched, or its refusal.
    type CountedDispatch = dyn Fn(&SimUniforms, &Cell<u32>) -> Result<(), DispatchError>;

    /// `dispatch`, counting its launches.
    fn counted(u: &SimUniforms, launched: &Cell<u32>) -> Result<(), DispatchError> {
        dispatch(u, |_| launched.set(launched.get() + 1))
    }

    #[test]
    fn collision_softening_positive_epsilon_refused() {
        check_positive_epsilon_refused(&counted);
    }

    negative_control!(
        collision_softening_positive_epsilon_refused,
        "a dispatch blind to epsilon launches a softened-tagged run with Newtonian gravity",
        expected = "is dispatched",
        check_positive_epsilon_refused(&|u, launched| counted(
            &SimUniforms { epsilon: 0.0, ..*u },
            launched
        ))
    );

    /// The physics review of PR #348: a carried length or threshold whose branch would silently read as "never"
    /// (`r_coll`, `tau`, `r_close` NaN, ±∞ or negative; `eps_E`, `eps_L` NaN or ±∞) is refused through `dispatch` itself,
    /// which launches nothing, at the default horizon and at the longest accepted one alike; the same keys with the value
    /// restored launch once.
    fn check_carried_refused_launches_nothing(rule_dispatch: &CountedDispatch) {
        type Set = fn(SimUniforms, f64) -> SimUniforms;
        let lengths: [(&str, Set); 3] = [
            ("r_coll", |u, x| SimUniforms { r_coll: x, ..u }),
            ("tau", |u, x| SimUniforms { tau: x, ..u }),
            ("r_close", |u, x| SimUniforms { r_close: x, ..u }),
        ];
        let floors: [(&str, Set); 2] = [
            ("eps_E", |u, x| SimUniforms { eps_e: x, ..u }),
            ("eps_L", |u, x| SimUniforms { eps_l: x, ..u }),
        ];
        let non_finite = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY];
        let negative = [-f64::from_bits(1), -1e-3, -1.0];
        for base in [SimUniforms::default(), at(200.0)] {
            assert!(
                validate(&base).is_ok(),
                "the base sim key at T = {} is refused",
                base.t_horizon
            );
            let cases = lengths
                .iter()
                .flat_map(|&(n, s)| non_finite.iter().chain(&negative).map(move |&x| (n, s, x)))
                .chain(
                    floors
                        .iter()
                        .flat_map(|&(n, s)| non_finite.iter().map(move |&x| (n, s, x))),
                );
            for (name, set, x) in cases {
                let launched = Cell::new(0);
                let got = rule_dispatch(&set(base, x), &launched);
                assert!(
                    got.is_err() && launched.get() == 0,
                    "{name} = {x} at T = {} is dispatched {} time(s): {got:?}",
                    base.t_horizon,
                    launched.get()
                );
                let reason = got.unwrap_err().to_string();
                assert!(
                    reason.contains(name),
                    "{name} = {x}'s refusal does not name it: {reason}"
                );
            }
            let launched = Cell::new(0);
            assert!(
                rule_dispatch(&base, &launched).is_ok() && launched.get() == 1,
                "the base sim key at T = {} did not launch once",
                base.t_horizon
            );
        }
    }

    #[test]
    fn carried_refused_launches_nothing() {
        check_carried_refused_launches_nothing(&counted);
    }

    negative_control!(
    carried_refused_launches_nothing,
    "a dispatch that checks only the horizon and the table launches a NaN r_coll, collisions silently off",
    expected = "is dispatched 1 time(s)",
    check_carried_refused_launches_nothing(&|u, launched| {
        let d = SimUniforms::default();
        counted(
            &SimUniforms {
                r_coll: d.r_coll,
                tau: d.tau,
                r_close: d.r_close,
                eps_e: d.eps_e,
                eps_l: d.eps_l,
                ..*u
            },
            launched,
        )
    })
);

    // ── the horizon's range ─────────────────────────────────────────────────────────────────────────────

    /// The reason gives for a horizon below the floor.
    const BELOW_FLOOR: &str = "below one closure window (0.4) the escape arm cannot fire";

    /// `rule`, at the default sim key with the horizon `T` set by the settings, accepts every `T` in `[0.4, 200]`: the
    /// edges and their neighbours, the verify's values, the `T/65535` crossover's neighbourhood ulp by ulp, and a dense
    /// sweep; each accepted with `⌈T/dt_macro⌉ ≤ 65535` and equal to the f64 ceiling of the carried pair.
    fn check_range_accepted(rule: &Rule) {
        let mut ts = vec![
            0.4,
            0.4f64.next_up(),
            0.5,
            1.0,
            10.0,
            50.0,
            65.535,
            100.0,
            200.0f64.next_down(),
            200.0,
        ];
        let mut x = 65.535f64;
        for _ in 0..2000 {
            x = x.next_down();
        }
        for _ in 0..4000 {
            ts.push(x);
            x = x.next_up();
        }
        let mut x = 200.0f64;
        for _ in 0..2000 {
            ts.push(x);
            x = x.next_down();
        }
        let mut rng = Rng(0x2545_F491_4F6C_DD1D);
        for _ in 0..20_000 {
            ts.push(rng.uniform(0.4, 200.0));
        }
        for t in ts {
            let u = at(t);
            match rule(&u) {
                Ok(steps) => {
                    assert!(steps <= 65535, "T = {t} dispatched at {steps} steps");
                    assert_eq!(
                        steps as f64,
                        (t / u.dt_macro).ceil(),
                        "T = {t}: horizon_steps is not ⌈T/dt_macro⌉"
                    );
                }
                Err(e) => panic!("T = {t} in [0.4, 200] is refused at dispatch: {e}"),
            }
        }
        assert_eq!(rule(&at(200.0)), Ok(65535), "T = 200 is not 65535 steps");
        for t in [0.4, 0.5, 10.0] {
            assert_eq!(at(t).dt_macro, 1e-3, "dt_macro at T = {t} is not 10⁻³");
        }
    }

    #[test]
    fn horizon_default_range_accepted() {
        assert_eq!(
            SimUniforms::default().t_horizon,
            50.0,
            "default T_horizon is not 50"
        );
        check_range_accepted(&real);
    }

    negative_control!(
        horizon_default_range_accepted,
        "the range before the floor moved, floored at 50, refuses T = 10",
        expected = "in [0.4, 200] is refused at dispatch",
        check_range_accepted(&|u: &SimUniforms| {
            if u.t_horizon < 50.0 {
                Err(DispatchError::HorizonBelowWindow {
                    t_horizon: u.t_horizon,
                    escape_window: 50.0,
                })
            } else {
                real(u)
            }
        })
    );

    /// `rule` refuses `T` below the floor, 0.39, 0, −1, the f64 just below 0.4 and the least positive, each with 's
    /// reason; and `T` above the cap, the f64 just above 200 and 1000, and `T` not a number or infinite.
    fn check_range_refused(rule: &Rule) {
        for t in [0.39, 0.0, -1.0, 0.4f64.next_down(), f64::from_bits(1), -0.0] {
            match rule(&at(t)) {
                Ok(steps) => panic!("T = {t}, below 0.4, is accepted at {steps} steps"),
                Err(e) => {
                    let reason = e.to_string();
                    assert!(
                        reason.contains(BELOW_FLOOR),
                        "T = {t} is refused, but not with the floor's reason: {reason}"
                    );
                }
            }
        }
        for t in [
            200.0f64.next_up(),
            1000.0,
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
        ] {
            assert!(
                rule(&at(t)).is_err(),
                "T = {t}, outside [0.4, 200], is accepted"
            );
        }
    }

    #[test]
    fn horizon_default_below_floor_refused() {
        check_range_refused(&real);
    }

    negative_control!(
        horizon_default_below_floor_refused,
        "the interim range (0, 200] accepts 0.39",
        expected = "T = 0.39, below 0.4, is accepted",
        check_range_refused(&|u: &SimUniforms| {
            if u.t_horizon > 0.0 && u.t_horizon < 0.4 {
                Ok((u.t_horizon / u.dt_macro).ceil() as u32)
            } else {
                real(u)
            }
        })
    );

    // ── the table SimUniforms carries realises its law ───────────────────────────────────────────────────────

    /// `table` for `(r_sub, gamma_sub, n_max)` gives `N_sub = clamp(⌈(r_sub/r_min)^γ⌉, 1, N_max)` ('s
    /// specification) at every sampled `r_min` whose `(r_sub/r_min)^γ` is not within `4γ` f32 ulps (relative) of a whole
    /// number: there the f32 rounding of the threshold and of `d²` (each half an ulp of `d²`, `γ/2` ulps of the power) may
    /// decide either side.
    fn check_table_realises_law(table: &NsubThresholds, r_sub: f64, gamma: f64, n_max: u32) {
        let mut rng = Rng(0x0123_4567_89AB_CDEF);
        let mut checked = 0;
        for _ in 0..50_000 {
            let r_min = r_sub * 10f64.powf(rng.uniform(-2.5, 0.5));
            let x = (r_sub / r_min).powf(gamma);
            if (x - x.round()).abs() < 4.0 * gamma * f64::from(f32::EPSILON) * x {
                continue;
            }
            let want = (x.ceil() as u64).clamp(1, u64::from(n_max)) as u32;
            let d2 = (r_min * r_min) as f32;
            let got = n_sub(d2, table, n_max);
            assert_eq!(
            got, want,
            "r_min = {r_min} under (r_sub, gamma_sub, N_max) = ({r_sub}, {gamma}, {n_max}): N_sub {got}, the law {want}"
        );
            checked += 1;
        }
        assert!(checked > 49_000, "only {checked} samples away from edges");
    }

    #[test]
    fn sim_uniforms_nsub_table_realises_law() {
        let (r_sub, gamma, n_max) = (0.08, 2.0, 37);
        let u = SimUniforms::default()
            .with_substep_law(r_sub, gamma, n_max)
            .expect("a changed law within L_max is generated");
        assert!(validate(&u).is_ok(), "the changed law's sim key is refused");
        check_table_realises_law(&u.thresholds, r_sub, gamma, n_max);
        check_table_realises_law(&SimUniforms::default().thresholds, 0.05, 1.5, 64);
    }

    negative_control!(
        sim_uniforms_nsub_table_realises_law,
        "the default table under the changed law is not that law",
        expected = "N_sub",
        check_table_realises_law(
            &kernel::driver::nsub_table::pack(
                &kernel::generated::nsub_thresholds::DEFAULT_THRESHOLD_BITS
            ),
            0.08,
            2.0,
            37
        )
    );

    /// `build` makes the sim key with `N_max = n`; `L_max + 1` is the generator's typed refusal and launches nothing,
    /// `L_max` dispatches.
    fn check_n_max_refused(build: &dyn Fn(u32) -> SimUniforms) {
        let launched = Cell::new(0);
        let over = NSUB_TABLE_MAX as u32 + 1;
        let r = dispatch(&build(over), |_| launched.set(launched.get() + 1));
        assert!(
        matches!(
            r,
            Err(DispatchError::Nsub(NsubTableError::NMaxAboveTable { n_max })) if n_max == over
        ) && launched.get() == 0,
        "N_max = L_max + 1 = {over} is not the generator's refusal, or launched: {r:?}, {} launch(es)",
        launched.get()
    );
        let max = NSUB_TABLE_MAX as u32;
        assert!(
            dispatch(&build(max), |_| ()).is_ok(),
            "N_max = L_max = {max} is refused"
        );
    }

    #[test]
    fn sim_uniforms_nsub_table_n_max_refused() {
        check_n_max_refused(&|n| {
            let d = SimUniforms::default();
            match d.with_substep_law(d.r_sub, d.gamma_sub, n) {
                Ok(u) => u,
                Err(_) => SimUniforms { n_max: n, ..d },
            }
        });
    }

    negative_control!(
        sim_uniforms_nsub_table_n_max_refused,
        "an N_max clamped to L_max on the host is dispatched, not refused",
        expected = "is not the generator's refusal",
        check_n_max_refused(&|n| {
            let d = SimUniforms::default();
            d.with_substep_law(d.r_sub, d.gamma_sub, n.min(NSUB_TABLE_MAX as u32))
                .expect("clamped")
        })
    );
}

/// The macro step's refusals at the kernel's f32.
/// The small edge is the substep's: the kernel steps by `dt_macro / N_sub`, smallest at `N_max`, and that value at f32
/// must be a normal f32, since a backend that flushes subnormal results reads a subnormal substep as 0 where the CPU
/// keeps it (the refusal stands by decision under, recorded on the PR). So the floor moves with `N_max`:
/// `2⁻¹²⁶ · N_max`, `2⁻¹²⁰` at the default 64.
///
/// The horizon and window are chosen so the step count is 1 and neither is what refuses: the default ones for a
/// large step, the step's own size for a small one.
mod dt_macro_at_f32 {
    use engine::contract::sim_uniforms::SimUniforms;
    use engine::dispatch::validate::{validate, DispatchError};
    use validation::negative_control;

    /// A dispatch under test: what it hands the f32 kernel, or its refusal.
    type Rule = dyn Fn(&SimUniforms) -> Result<f32, DispatchError>;

    /// The real dispatch.
    fn real(u: &SimUniforms) -> Result<f32, DispatchError> {
        validate(u).map(|v| v.wrapper_uniforms_f32().dt_macro)
    }

    /// The default sim key at step `dt`, with one macro-step to the horizon.
    fn one_step(dt: f64) -> SimUniforms {
        one_step_at(SimUniforms::default().n_max, dt)
    }

    /// [`one_step`] under `n_max`, with the table the host generator produces for it.
    fn one_step_at(n_max: u32, dt: f64) -> SimUniforms {
        let d = SimUniforms::default();
        let d = d
            .with_substep_law(d.r_sub, d.gamma_sub, n_max)
            .expect("n_max is within the table");
        if dt >= d.t_horizon {
            SimUniforms { dt_macro: dt, ..d }
        } else {
            SimUniforms {
                dt_macro: dt,
                t_horizon: dt,
                escape_window: dt,
                ..d
            }
        }
    }

    /// The largest f64 below `x`, for `x` finite and positive.
    fn below(x: f64) -> f64 {
        f64::from_bits(x.to_bits() - 1)
    }

    /// The smallest f64 above `x`, for `x` finite and positive.
    fn above(x: f64) -> f64 {
        f64::from_bits(x.to_bits() + 1)
    }

    /// `dt` is refused as a `dt_macro`.
    fn assert_refused(rule: &Rule, dt: f64, side: &str) {
        let got = rule(&one_step(dt));
        assert!(
            matches!(got, Err(DispatchError::DtMacro { .. })),
            "{side}: dt_macro {dt:e} is not refused: {got:?}"
        );
    }

    /// `dt` is accepted, and the kernel is handed `want`.
    fn assert_handed(rule: &Rule, dt: f64, want: f32) {
        let got = rule(&one_step(dt));
        assert_eq!(got, Ok(want), "dt_macro {dt:e}");
    }

    /// The large edge: past `f32::MAX + ½ulp` the kernel's step is infinite.
    fn check_large_edge(rule: &Rule) {
        let tie = f64::from(f32::MAX) + 2f64.powi(103);
        assert_handed(rule, f64::from(f32::MAX), f32::MAX);
        assert_handed(rule, below(tie), f32::MAX);
        assert_refused(rule, tie, "large");
        assert_refused(rule, above(tie), "large");
        assert_refused(rule, 2f64.powi(128), "large");
        assert_refused(rule, f64::MAX, "large");
    }

    /// The small edge at the default `N_max = 64`. The smallest value whose exact `dt / 64` is normal is `2⁻¹²⁰`, and it
    /// is handed on, as are the values rounding up to it, `2⁻¹²⁰ − 2⁻¹⁴⁵` (a tie, going to the even mantissa) among them.
    /// `2⁻¹²⁰ − 2⁻¹⁴³`, two f32 ulps down, has an exact and subnormal quotient, and is refused, and so is everything under
    /// it down to the former edges: `2⁻¹⁴⁹`, the least subnormal, and `2⁻¹⁵⁰`, which rounds to 0.
    ///
    /// `2⁻¹²⁰ − 2⁻¹⁴⁴`, the one f32 between, is pinned neither way: its exact quotient is subnormal, and round-to-nearest
    /// carries it up to `2⁻¹²⁶`. Which side it belongs on is reported to the orchestrator, not settled here.
    fn check_small_edge(rule: &Rule) {
        let floor = 2f64.powi(-120);
        let tie = floor - 2f64.powi(-145);
        assert_handed(rule, floor, 2f32.powi(-120));
        assert_handed(rule, above(floor), 2f32.powi(-120));
        assert_handed(rule, tie, 2f32.powi(-120));
        assert_handed(rule, above(tie), 2f32.powi(-120));
        assert_refused(rule, floor - 2f64.powi(-143), "small");
        assert_refused(rule, 2f64.powi(-121), "small");
        assert_refused(rule, 2f64.powi(-126), "small");
        assert_refused(rule, 2f64.powi(-149), "small");
        assert_refused(rule, above(2f64.powi(-150)), "small");
        assert_refused(rule, 2f64.powi(-150), "small");
        assert_refused(rule, below(2f64.powi(-150)), "small");
        assert_refused(rule, 1e-300, "small");
        assert_refused(rule, f64::from_bits(1), "small");
    }

    /// The floor follows `N_max`, not a fixed count: `2⁻¹²⁶ · N_max` is handed on and a lower f32 refused, at `N_max` 1
    /// (the substep is the macro-step), 63 (no power of two, so the quotient is a real division) and 256 (the table's
    /// length), where `2⁻¹¹⁹`, admitted at 64, is under the floor. The large edge does not move with it.
    fn check_substep_rule(rule: &Rule) {
        let least_normal = 2f64.powi(-126);
        let handed = |n: u32, dt: f64| {
            assert_eq!(
                rule(&one_step_at(n, dt)),
                Ok(dt as f32),
                "N_max {n}: dt_macro {dt:e} is not handed on"
            );
        };
        let refused = |n: u32, dt: f64| {
            let got = rule(&one_step_at(n, dt));
            assert!(
                matches!(got, Err(DispatchError::DtMacro { .. })),
                "N_max {n}: dt_macro {dt:e} is not refused: {got:?}"
            );
        };
        handed(1, least_normal);
        refused(1, least_normal - 2f64.powi(-149));
        refused(1, 2f64.powi(-149));
        handed(63, 63.0 * least_normal);
        handed(63, 64.0 * least_normal);
        refused(63, 62.0 * least_normal);
        handed(256, 256.0 * least_normal);
        refused(256, 255.0 * least_normal);
        refused(256, 2f64.powi(-119));
        handed(256, f64::from(f32::MAX));
    }

    /// Over every binary exponent of f64, subnormals included, and three mantissas each: dispatch accepts exactly the
    /// values that stay finite at f32 with a normal smallest substep, and what it hands the kernel is that value rounded
    /// once. None of these values is the f32 [`check_small_edge`] leaves unpinned.
    fn check_every_exponent(rule: &Rule) {
        let mut accepted = 0u32;
        let mut refused = 0u32;
        let values = (0..=2046u64)
            .flat_map(|exp| [0u64, 1, (1 << 52) - 1].map(move |m| f64::from_bits((exp << 52) | m)));
        let n_max = SimUniforms::default().n_max as f32;
        for dt in values.filter(|&dt| dt > 0.0) {
            let rounded = dt as f32;
            if rounded.is_finite() && (rounded / n_max).is_normal() {
                assert_handed(rule, dt, rounded);
                accepted += 1;
            } else {
                assert_refused(rule, dt, "sweep");
                refused += 1;
            }
        }
        // The sweep reaches both sides of the rounding, so neither arm is vacuous.
        assert!(
            accepted > 500 && refused > 3000,
            "the sweep is thin: {accepted} accepted, {refused} refused"
        );
    }

    #[test]
    fn dt_macro_f32_edges() {
        check_large_edge(&real);
        check_small_edge(&real);
    }

    /// A rule refusing only what fails at f64, then handing on the rounding: the controls' rule.
    #[cfg(feature = "controls")]
    fn f64_only(u: &SimUniforms) -> Result<f32, DispatchError> {
        if !(u.dt_macro.is_finite() && u.dt_macro > 0.0) {
            return Err(DispatchError::DtMacro {
                dt_macro: u.dt_macro,
            });
        }
        Ok(u.dt_macro as f32)
    }

    negative_control!(
        dt_macro_f32_edges,
        "a dispatch checking dt_macro at f64 only hands the kernel an infinite step past the tie",
        expected = "large: dt_macro",
        check_large_edge(&f64_only)
    );

    mod refuses_at_the_written_limit {
        use super::*;
        negative_control!(
        dt_macro_f32_edges,
        "a dispatch refusing above f32::MAX itself refuses values that round to f32::MAX, a step the kernel can take",
        expected = "dt_macro",
        check_large_edge(&|u: &SimUniforms| {
            if u.dt_macro > f64::from(f32::MAX) {
                return Err(DispatchError::DtMacro {
                    dt_macro: u.dt_macro,
                });
            }
            f64_only(u)
        })
    );
    }

    mod only_the_large_edge {
        use super::*;
        negative_control!(
            dt_macro_f32_edges,
            "a dispatch guarding infinity alone hands the kernel a step of 0, where no time passes",
            expected = "small: dt_macro",
            check_small_edge(&|u: &SimUniforms| {
                if (u.dt_macro as f32).is_infinite() {
                    return Err(DispatchError::DtMacro {
                        dt_macro: u.dt_macro,
                    });
                }
                f64_only(u)
            })
        );
    }

    mod only_a_nonzero_step {
        use super::*;
        negative_control!(
        dt_macro_f32_edges,
        "a dispatch refusing only a step of 0 at f32 hands the kernel a substep a flushing backend reads as 0",
        expected = "small: dt_macro",
        check_small_edge(&|u: &SimUniforms| {
            if u.dt_macro as f32 == 0.0 {
                return Err(DispatchError::DtMacro {
                    dt_macro: u.dt_macro,
                });
            }
            f64_only(u)
        })
    );
    }

    mod quotient_at_f64 {
        use super::*;
        negative_control!(
        dt_macro_f32_edges,
        "a dispatch taking the quotient before the rounding refuses values the kernel receives as the floor",
        expected = "dt_macro",
        check_small_edge(&|u: &SimUniforms| {
            if u.dt_macro / f64::from(u.n_max) < f64::from(f32::MIN_POSITIVE) {
                return Err(DispatchError::DtMacro {
                    dt_macro: u.dt_macro,
                });
            }
            f64_only(u)
        })
    );
    }

    #[test]
    fn dt_macro_f32_smallest_substep_follows_n_max() {
        check_substep_rule(&real);
    }

    negative_control!(
    dt_macro_f32_smallest_substep_follows_n_max,
    "a dispatch with its floor fixed at the default N_max refuses a normal substep at N_max = 1",
    expected = "N_max 1: dt_macro",
    check_substep_rule(&|u: &SimUniforms| {
        if ((u.dt_macro as f32) / 64.0).is_normal() {
            return f64_only(u);
        }
        Err(DispatchError::DtMacro {
            dt_macro: u.dt_macro,
        })
    })
);

    mod macro_step_alone {
        use super::*;
        negative_control!(
            dt_macro_f32_smallest_substep_follows_n_max,
            "a dispatch asking only that dt_macro be normal hands N_max = 63 a subnormal substep",
            expected = "N_max 63: dt_macro",
            check_substep_rule(&|u: &SimUniforms| {
                if (u.dt_macro as f32).is_normal() {
                    return f64_only(u);
                }
                Err(DispatchError::DtMacro {
                    dt_macro: u.dt_macro,
                })
            })
        );
    }

    #[test]
    fn dt_macro_f32_every_exponent() {
        check_every_exponent(&real);
    }

    negative_control!(
    dt_macro_f32_every_exponent,
    "a dispatch checking dt_macro at f64 only accepts the first value the kernel cannot step by",
    expected = "sweep: dt_macro",
    check_every_exponent(&f64_only)
);

    /// An ordinary key's step is not disturbed by the check: the default's `10⁻³`, and `T/65535` at the cap.
    fn check_ordinary(rule: &Rule) {
        let d = SimUniforms::default();
        assert_eq!(rule(&d), Ok(1e-3f64 as f32), "the default key");
        let cap = d.with_horizon(200.0);
        assert_eq!(rule(&cap), Ok((200.0f64 / 65535.0) as f32), "T = 200");
    }

    #[test]
    fn dt_macro_f32_ordinary_keys_unchanged() {
        check_ordinary(&real);
    }

    negative_control!(
    dt_macro_f32_ordinary_keys_unchanged,
    "a dispatch refusing every step below f32's normal range's top would refuse the default key",
    expected = "the default key",
    check_ordinary(&|u: &SimUniforms| Err(DispatchError::DtMacro {
        dt_macro: u.dt_macro
    }))
);
}

/// Thresholds that must be positive.
/// Each of `+0`, `-0` and a negative value (the least subnormal included) is refused through `dispatch` itself, which
/// launches nothing and names the value, at the default horizon and the longest accepted one; the least positive
/// value is accepted and launches once. `r_coll = 0` and `r_close = 0` stay accepted (Part 7's "refuses to
/// regularise"; a length, not a threshold): the new refusal does not spill onto them.
mod positive_thresholds {
    use std::cell::Cell;

    use engine::contract::sim_uniforms::SimUniforms;
    use engine::dispatch::validate::{dispatch, DispatchError};
    use validation::negative_control;

    /// A dispatch under test, counting its launches.
    type CountedDispatch = dyn Fn(&SimUniforms, &Cell<u32>) -> Result<(), DispatchError>;

    /// `dispatch`, counting its launches.
    fn counted(u: &SimUniforms, launched: &Cell<u32>) -> Result<(), DispatchError> {
        dispatch(u, |_| launched.set(launched.get() + 1))
    }

    /// The default sim key at the horizon `t`.
    fn at(t: f64) -> SimUniforms {
        SimUniforms::default().with_horizon(t)
    }

    type Set = fn(SimUniforms, f64) -> SimUniforms;

    /// The settling threshold and the two drift floors, each with its name as a refusal gives it.
    const POSITIVE: [(&str, Set); 3] = [
        ("tau", |u, x| SimUniforms { tau: x, ..u }),
        ("eps_E", |u, x| SimUniforms { eps_e: x, ..u }),
        ("eps_L", |u, x| SimUniforms { eps_l: x, ..u }),
    ];

    /// `u` dispatched: refused, nothing launched, the reason naming `name`.
    fn assert_refused(rule: &CountedDispatch, u: &SimUniforms, name: &str, x: f64) {
        let launched = Cell::new(0);
        let got = rule(u, &launched);
        assert!(
            got.is_err() && launched.get() == 0,
            "{name} = {x:?} at T = {} is dispatched {} time(s): {got:?}",
            u.t_horizon,
            launched.get()
        );
        let reason = got.unwrap_err().to_string();
        assert!(
            reason.contains(name),
            "{name} = {x:?}'s refusal does not name it: {reason}"
        );
    }

    /// `u` dispatched: accepted and launched exactly once.
    fn assert_launches_once(rule: &CountedDispatch, u: &SimUniforms, what: &str) {
        let launched = Cell::new(0);
        let got = rule(u, &launched);
        assert!(
            got.is_ok() && launched.get() == 1,
            "{what} at T = {} is not launched once ({} launch(es)): {got:?}",
            u.t_horizon,
            launched.get()
        );
    }

    /// `tau`, `eps_E` and `eps_L` at `+0`, `-0` and negative values are refused and launch nothing; the least positive
    /// value and a large one are accepted.
    fn check_zero_and_negative_refused(rule: &CountedDispatch) {
        let refused = [0.0, -0.0, -f64::from_bits(1), -1e-6, -1.0];
        let accepted = [f64::from_bits(1), f64::MIN_POSITIVE, 1e-6, 1.0];
        for base in [SimUniforms::default(), at(200.0)] {
            for (name, set) in POSITIVE {
                for x in refused {
                    assert_refused(rule, &set(base, x), name, x);
                }
                for x in accepted {
                    assert_launches_once(rule, &set(base, x), &format!("{name} = {x:?}"));
                }
            }
        }
    }

    #[test]
    fn positive_thresholds_zero_and_negative_refused() {
        check_zero_and_negative_refused(&counted);
    }

    negative_control!(
    positive_thresholds_zero_and_negative_refused,
    "a dispatch that refuses only non-finite tau, eps_E and eps_L launches tau = 0, escape silently off",
    expected = "tau = 0.0 at T = 50 is dispatched 1 time(s)",
    check_zero_and_negative_refused(&|u, launched| {
        let d = SimUniforms::default();
        // The rule before F3 and F4: a finite value, however small or signed, passes.
        let fix = |x: f64, def: f64| if x.is_finite() { def } else { x };
        counted(
            &SimUniforms {
                tau: fix(u.tau, d.tau),
                eps_e: fix(u.eps_e, d.eps_e),
                eps_l: fix(u.eps_l, d.eps_l),
                ..*u
            },
            launched,
        )
    })
);

    negative_control!(
        positive_thresholds_signed_zero_floor,
        "a dispatch that refuses eps_E = -0 but launches eps_E = +0, a 0/0 drift at E0 = 0",
        expected = "eps_E = 0.0 at T = 50 is dispatched 1 time(s)",
        check_zero_and_negative_refused(&|u, launched| {
            let d = SimUniforms::default();
            let eps_e = if u.eps_e.to_bits() == 0 {
                d.eps_e
            } else {
                u.eps_e
            };
            counted(&SimUniforms { eps_e, ..*u }, launched)
        })
    );

    /// `r_coll = 0` and `r_close = 0` (±0) stay accepted and launch once: the positivity rule is the threshold's and the
    /// floors', not the lengths'.
    fn check_lengths_zero_accepted(rule: &CountedDispatch) {
        let lengths: [(&str, Set); 2] = [
            ("r_coll", |u, x| SimUniforms { r_coll: x, ..u }),
            ("r_close", |u, x| SimUniforms { r_close: x, ..u }),
        ];
        for base in [SimUniforms::default(), at(200.0)] {
            for (name, set) in lengths {
                for x in [0.0, -0.0] {
                    assert_launches_once(rule, &set(base, x), &format!("{name} = {x:?}"));
                }
            }
        }
    }

    #[test]
    fn lengths_zero_still_accepted() {
        check_lengths_zero_accepted(&counted);
    }

    negative_control!(
        lengths_zero_still_accepted,
        "a dispatch that applies the positivity rule to r_coll refuses Part 7's r_coll = 0",
        expected = "r_coll = 0.0 at T = 50 is not launched once",
        check_lengths_zero_accepted(&|u, launched| {
            if u.r_coll == 0.0 {
                counted(&SimUniforms { tau: 0.0, ..*u }, launched)
            } else {
                counted(u, launched)
            }
        })
    );
}

/// Dispatch refuses a gravitational constant or total mass other than 1.
/// Every name starts `units_refusal` so that the acceptance command runs it. What these add to the task's own tests:
/// - the two values next to 1 are refused at f64, where a check at the kernel's f32 reads both as 1;
/// - any NaN and either ∞, its bits carried unchanged, where a check on finite values passes them;
/// - the reason parses: the field's name as a word and the value at full precision, `m_total`'s reason not naming `g`;
/// - `G·M = 1` with neither 1 is refused, where the one number import divides by, `√(GM)`, would read it as a unit;
/// - the refusal holds at the ends of the horizon's range and of the `N_max` range, not at the default sim key alone;
/// - the module note's order against every earlier refusal, not two of them;
/// - the boundary itself: what dispatch refuses, `validation::import` converts or refuses (dd_validation_orbits §2).
mod units_refusals {
    use std::cell::Cell;

    use engine::contract::sim_uniforms::SimUniforms;
    use engine::dispatch::validate::{dispatch, validate, DispatchError};
    use kernel::decode::Ic;
    use validation::import::{import, unit_state, Start};
    use validation::negative_control;

    /// A dispatch under test, counting its launches.
    type Rule = dyn Fn(&SimUniforms, &Cell<u32>) -> Result<(), DispatchError>;

    /// `dispatch`, counting its launches.
    fn counted(u: &SimUniforms, launched: &Cell<u32>) -> Result<(), DispatchError> {
        dispatch(u, |_| launched.set(launched.get() + 1))
    }

    /// A dispatch that reads as 1 every `g` and `m_total` that `reads_as_one` says it does.
    #[cfg(feature = "controls")]
    fn reading(
        u: &SimUniforms,
        launched: &Cell<u32>,
        reads_as_one: fn(f64) -> bool,
    ) -> Result<(), DispatchError> {
        let one = |x: f64| if reads_as_one(x) { 1.0 } else { x };
        let read = SimUniforms {
            g: one(u.g),
            m_total: one(u.m_total),
            ..*u
        };
        counted(&read, launched)
    }

    /// The two carried units, as the requirement names them.
    #[derive(Clone, Copy, Debug)]
    enum Field {
        G,
        MTotal,
    }

    /// Both carried units.
    const FIELDS: [Field; 2] = [Field::G, Field::MTotal];

    impl Field {
        /// The field's name in a reason.
        fn name(self) -> &'static str {
            match self {
                Field::G => "g",
                Field::MTotal => "m_total",
            }
        }

        /// The other field's name.
        fn other_name(self) -> &'static str {
            match self {
                Field::G => "m_total",
                Field::MTotal => "g",
            }
        }

        /// The default sim key with this field at `x`.
        fn at(self, x: f64) -> SimUniforms {
            self.on(SimUniforms::default(), x)
        }

        /// `u` with this field at `x`.
        fn on(self, u: SimUniforms, x: f64) -> SimUniforms {
            match self {
                Field::G => SimUniforms { g: x, ..u },
                Field::MTotal => SimUniforms { m_total: x, ..u },
            }
        }

        /// The value `e` carries, if `e` is this field's own refusal.
        fn own(self, e: &DispatchError) -> Option<f64> {
            match (self, *e) {
                (Field::G, DispatchError::GravitationalConstant { g }) => Some(g),
                (Field::MTotal, DispatchError::TotalMass { m_total }) => Some(m_total),
                _ => None,
            }
        }
    }

    /// `rule` refuses `field` at each of `values`: nothing launched, and this field's own refusal, its value bit for bit.
    fn check_refused(rule: &Rule, field: Field, values: &[f64]) {
        let name = field.name();
        for &x in values {
            let launched = Cell::new(0);
            let got = rule(&field.at(x), &launched);
            assert!(
                got.is_err() && launched.get() == 0,
                "{name} = {x:?} is dispatched {} time(s): {got:?}",
                launched.get()
            );
            assert_eq!(
                got.as_ref()
                    .err()
                    .and_then(|e| field.own(e))
                    .map(f64::to_bits),
                Some(x.to_bits()),
                "{name} = {x:?} is not refused as {name}: {got:?}"
            );
        }
    }

    /// The list the requirement names: 2, 0, −1, the nearest f64 on either side of 1, NaN and ±∞; and −0, the other 0.
    fn listed() -> [f64; 9] {
        let one = 1.0_f64;
        [
            2.0,
            0.0,
            -0.0,
            -1.0,
            one.next_down(),
            one.next_up(),
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
        ]
    }

    #[test]
    fn units_refusal_listed_g() {
        check_refused(&counted, Field::G, &listed());
    }

    negative_control!(
        units_refusal_listed_g,
        "a check_carried that skips g",
        expected = "is dispatched",
        check_refused(
            &|u: &SimUniforms, l: &Cell<u32>| counted(&SimUniforms { g: 1.0, ..*u }, l),
            Field::G,
            &listed()
        )
    );

    #[test]
    fn units_refusal_listed_m_total() {
        check_refused(&counted, Field::MTotal, &listed());
    }

    negative_control!(
        units_refusal_listed_m_total,
        "a check_carried that skips m_total",
        expected = "is dispatched",
        check_refused(
            &|u: &SimUniforms, l: &Cell<u32>| counted(&SimUniforms { m_total: 1.0, ..*u }, l),
            Field::MTotal,
            &listed()
        )
    );

    /// The values within an f32 rounding of 1, none of them 1 at f64.
    fn beside_one() -> [f64; 4] {
        let one = 1.0_f64;
        [
            one.next_down(),
            one.next_up(),
            one.next_down().next_down(),
            one.next_up().next_up(),
        ]
    }

    /// The f32 kernel reads every one of these as 1, so a refusal has to be made at f64.
    #[test]
    fn units_refusal_beside_one() {
        for field in FIELDS {
            check_refused(&counted, field, &beside_one());
        }
    }

    negative_control!(
        units_refusal_beside_one,
        "units compared after rounding to the kernel's f32",
        expected = "is dispatched",
        for field in FIELDS {
            check_refused(
                &|u: &SimUniforms, l: &Cell<u32>| reading(u, l, |x| x as f32 == 1.0),
                field,
                &beside_one(),
            );
        }
    );

    /// Every NaN and both infinities: a quiet NaN of either sign, a signalling one, ±∞.
    fn not_finite() -> [f64; 5] {
        [
            f64::NAN,
            f64::from_bits(0xFFF8_0000_0000_0001),
            f64::from_bits(0x7FF0_0000_0000_0001),
            f64::INFINITY,
            f64::NEG_INFINITY,
        ]
    }

    #[test]
    fn units_refusal_not_finite() {
        for field in FIELDS {
            check_refused(&counted, field, &not_finite());
        }
    }

    negative_control!(
        units_refusal_not_finite,
        "a check that reads only finite values",
        expected = "is dispatched",
        for field in FIELDS {
            check_refused(
                &|u: &SimUniforms, l: &Cell<u32>| reading(u, l, |x| !x.is_finite()),
                field,
                &not_finite(),
            );
        }
    );

    /// Each field's refusal is its own: `g` is never reported as `m_total`, nor the reverse.
    #[test]
    fn units_refusal_typed_by_field() {
        for field in FIELDS {
            check_refused(&counted, field, &[2.0]);
        }
    }

    negative_control!(
        units_refusal_typed_by_field,
        "one refusal for both fields, reporting g as m_total",
        expected = "is not refused as g",
        check_refused(
            &|u: &SimUniforms, l: &Cell<u32>| counted(u, l).map_err(|e| match e {
                DispatchError::GravitationalConstant { g } =>
                    DispatchError::TotalMass { m_total: g },
                other => other,
            }),
            Field::G,
            &[2.0]
        )
    );

    /// The words of a reason.
    fn words(reason: &str) -> Vec<&str> {
        reason
            .split(|c: char| c.is_whitespace() || ",:;()=".contains(c))
            .filter(|w| !w.is_empty())
            .collect()
    }

    /// `read` gives a reason for each listed value that names the field as a word, not the other field, and gives the
    /// value in digits that parse back to it exactly (the two beside 1 need all of theirs).
    fn check_reason(read: &dyn Fn(&DispatchError) -> String) {
        for field in FIELDS {
            for x in listed() {
                let e = validate(&field.at(x)).unwrap_err();
                let reason = read(&e);
                let said = words(&reason);
                let name = field.name();
                assert!(
                    said.contains(&name),
                    "{name}'s refusal does not name it: {reason}"
                );
                assert!(
                    !said.contains(&field.other_name()),
                    "{name}'s refusal names the other field: {reason}"
                );
                let gives_value = said.iter().any(|w| {
                    w.parse::<f64>()
                        .is_ok_and(|v| v.to_bits() == x.to_bits() || (v.is_nan() && x.is_nan()))
                });
                assert!(
                    gives_value,
                    "{name}'s refusal does not give the value {x:?}: {reason}"
                );
            }
        }
    }

    #[test]
    fn units_refusal_reason_names_field_and_value() {
        check_reason(&|e: &DispatchError| e.to_string());
    }

    negative_control!(
        units_refusal_reason_names_field_and_value,
        "a reason that rounds the value it was given",
        expected = "does not give the value",
        check_reason(&|e: &DispatchError| match *e {
            DispatchError::GravitationalConstant { g } => format!("g {g:.3} is refused"),
            DispatchError::TotalMass { m_total } => format!("m_total {m_total:.3} is refused"),
            other => other.to_string(),
        })
    );

    /// `G·M = 1` with neither 1 is still another unit system, though `√(GM)`, what import divides velocities by, is 1.
    fn check_product_one(rule: &Rule) {
        for (g, m_total) in [(2.0, 0.5), (0.5, 2.0), (4.0, 0.25), (-1.0, -1.0)] {
            let u = SimUniforms {
                g,
                m_total,
                ..SimUniforms::default()
            };
            let launched = Cell::new(0);
            let got = rule(&u, &launched);
            assert!(
                got.is_err() && launched.get() == 0,
                "g = {g}, m_total = {m_total} is dispatched: {got:?}"
            );
        }
    }

    #[test]
    fn units_refusal_product_of_one() {
        check_product_one(&counted);
    }

    negative_control!(
        units_refusal_product_of_one,
        "a check of the product G·M alone",
        expected = "is dispatched",
        check_product_one(&|u: &SimUniforms, l: &Cell<u32>| {
            let read = if u.g * u.m_total == 1.0 {
                SimUniforms {
                    g: 1.0,
                    m_total: 1.0,
                    ..*u
                }
            } else {
                *u
            };
            counted(&read, l)
        })
    );

    /// At the ends of `T ∈ [0.4, 200]` and at both sides of `T = 65.535`, where `dt_macro` changes form, at `N_max` 1 and
    /// 64: each sim key dispatches at `g = m_total = 1`, so the refusal is the units' and nothing else's.
    fn check_every_horizon(rule: &Rule) {
        let d = SimUniforms::default();
        for n_max in [1, 64] {
            for t in [0.4, 50.0, 65.535, 65.538, 200.0] {
                let u = d
                    .with_substep_law(d.r_sub, d.gamma_sub, n_max)
                    .unwrap()
                    .with_horizon(t);
                let launched = Cell::new(0);
                assert_eq!(rule(&u, &launched), Ok(()), "T = {t}, N_max = {n_max}");
                assert_eq!(launched.get(), 1);
                for field in FIELDS {
                    let refused = rule(&field.on(u, 2.0), &launched);
                    assert!(
                        refused.is_err() && launched.get() == 1,
                        "{} = 2 is dispatched at T = {t}, N_max = {n_max}",
                        field.name()
                    );
                }
            }
        }
    }

    #[test]
    fn units_refusal_every_horizon() {
        check_every_horizon(&counted);
    }

    negative_control!(
        units_refusal_every_horizon,
        "a refusal made at the default horizon alone",
        expected = "is dispatched at T",
        check_every_horizon(&|u: &SimUniforms, l: &Cell<u32>| {
            if u.t_horizon == SimUniforms::default().t_horizon {
                counted(u, l)
            } else {
                counted(
                    &SimUniforms {
                        g: 1.0,
                        m_total: 1.0,
                        ..*u
                    },
                    l,
                )
            }
        })
    );

    /// A sim key refused for each reason the module's note lists ahead of the units.
    fn earlier_refusals() -> Vec<(&'static str, SimUniforms)> {
        let d = SimUniforms::default();
        vec![
            (
                "escape_window",
                SimUniforms {
                    escape_window: 0.0,
                    ..d
                },
            ),
            ("t_horizon", d.with_horizon(1000.0)),
            ("dt_macro", SimUniforms { dt_macro: 0.0, ..d }),
            (
                "thresholds",
                SimUniforms {
                    r_sub: d.r_sub * 2.0,
                    ..d
                },
            ),
            ("r_coll", SimUniforms { r_coll: -1.0, ..d }),
            ("tau", SimUniforms { tau: 0.0, ..d }),
            ("r_close", SimUniforms { r_close: -1.0, ..d }),
            ("eps_e", SimUniforms { eps_e: 0.0, ..d }),
            ("eps_l", SimUniforms { eps_l: 0.0, ..d }),
            ("epsilon", SimUniforms { epsilon: 1e-3, ..d }),
        ]
    }

    /// The module note's order: every earlier refusal stands with both units wrong too, and `g` comes before `m_total`.
    fn check_note_order(rule: &Rule) {
        let wrong = |u: SimUniforms| SimUniforms {
            g: 2.0,
            m_total: 3.0,
            ..u
        };
        let launched = Cell::new(0);
        for (name, u) in earlier_refusals() {
            let alone = rule(&u, &launched);
            assert!(alone.is_err(), "the {name} sim key is not refused");
            assert_eq!(
                rule(&wrong(u), &launched),
                alone,
                "the units are refused ahead of {name}"
            );
        }
        assert_eq!(
            rule(&wrong(SimUniforms::default()), &launched),
            Err(DispatchError::GravitationalConstant { g: 2.0 }),
            "m_total is refused ahead of g"
        );
        assert_eq!(launched.get(), 0);
    }

    #[test]
    fn units_refusal_note_order() {
        check_note_order(&counted);
    }

    negative_control!(
        units_refusal_note_order,
        "units checked first, ahead of the rest of the note",
        expected = "the units are refused ahead of",
        check_note_order(&|u: &SimUniforms, l: &Cell<u32>| {
            if u.g == 1.0 {
                counted(u, l)
            } else {
                Err(DispatchError::GravitationalConstant { g: u.g })
            }
        })
    );

    /// `g = m_total = 1`, written as the literal the requirement gives, dispatches once and is the sim key accepted.
    fn check_one_dispatches(rule: &Rule) {
        let d = SimUniforms::default();
        assert_eq!((d.g, d.m_total), (1.0, 1.0), "the default units are not 1");
        let u = SimUniforms {
            g: 1.0,
            m_total: 1.0,
            ..d
        };
        let launched = Cell::new(0);
        assert_eq!(
            rule(&u, &launched),
            Ok(()),
            "g = m_total = 1 does not dispatch"
        );
        assert_eq!(
            launched.get(),
            1,
            "g = m_total = 1 launched other than once"
        );
    }

    #[test]
    fn units_refusal_one_dispatches_once() {
        check_one_dispatches(&counted);
        let accepted = validate(&SimUniforms::default()).unwrap();
        assert_eq!(accepted.uniforms().g.to_bits(), 1.0_f64.to_bits());
        assert_eq!(accepted.uniforms().m_total.to_bits(), 1.0_f64.to_bits());
    }

    negative_control!(
        units_refusal_one_dispatches_once,
        "a dispatch that refuses the unit it runs at",
        expected = "g = m_total = 1 does not dispatch",
        check_one_dispatches(&|u: &SimUniforms, _: &Cell<u32>| Err(
            DispatchError::GravitationalConstant { g: u.g }
        ))
    );

    /// A sim key is a key whether or not it dispatches: `g = 2` and `m_total = 2` still move it, and neither dispatches.
    fn check_keyed_not_dispatched(key_of: &dyn Fn(&SimUniforms) -> Vec<u8>) {
        let base = key_of(&SimUniforms::default());
        let keys = FIELDS.map(|field| {
            let u = field.at(2.0);
            let key = key_of(&u);
            assert_ne!(key, base, "{} = 2 does not move the sim key", field.name());
            assert!(validate(&u).is_err(), "{} = 2 dispatches", field.name());
            key
        });
        assert_ne!(keys[0], keys[1], "g and m_total share a sim-key byte");
    }

    #[test]
    fn units_refusal_keyed_not_dispatched() {
        check_keyed_not_dispatched(&SimUniforms::sim_key_bytes);
    }

    negative_control!(
        units_refusal_keyed_not_dispatched,
        "a sim key dropped along with the refusal",
        expected = "does not move the sim key",
        check_keyed_not_dispatched(&|u: &SimUniforms| SimUniforms {
            g: 1.0,
            m_total: 1.0,
            ..*u
        }
        .sim_key_bytes())
    );

    // ── The import boundary: what dispatch refuses, import converts or refuses ───────────────────────────────

    /// A generic start with its total mass `m_total`, its constant `g`, and its velocities multiplied by `speed`.
    fn start(g: f64, m_total: f64, speed: f64) -> Start {
        Start {
            name: "test".into(),
            citation: "none: a generic triangle".into(),
            g,
            m: [0.25, 0.25, 0.5].map(|m| m * m_total),
            r: [[1.0, 0.0], [-0.5, 0.75], [-0.25, -0.375]],
            v: [[0.0, 0.25], [0.125, -0.125], [-0.0625, -0.0625]].map(|v| v.map(|c| c * speed)),
        }
    }

    /// A state's bits.
    fn bits(x: &Ic<f64>) -> Vec<u64> {
        x.m.iter()
            .copied()
            .chain(x.r.iter().flatten().copied())
            .chain(x.p.iter().flatten().copied())
            .map(f64::to_bits)
            .collect()
    }

    /// A conversion to `G = 1`, `M = 1`.
    type Convert = dyn Fn(&Start) -> Result<Ic<f64>, String>;

    /// The recorded rescale's time rescaling (dd_validation_orbits §2, velocities `vᵢ/√(GM)`): a source at `G·M = 4` whose
    /// velocities are twice a unit source's is that unit source, bit for bit; the factors are powers of 2, so nothing
    /// rounds and no tolerance enters.
    fn check_converted(convert: &Convert) {
        let unit = bits(&convert(&start(1.0, 1.0, 1.0)).unwrap());
        for (what, s) in [
            ("another G", start(4.0, 1.0, 2.0)),
            ("another total mass", start(1.0, 4.0, 2.0)),
        ] {
            assert_eq!(
                bits(&convert(&s).unwrap()),
                unit,
                "a source in {what} is not converted to G = 1, M = 1"
            );
        }
    }

    #[test]
    fn units_refusal_import_converts() {
        check_converted(&unit_state);
    }

    negative_control!(
        units_refusal_import_converts,
        "an import that carries the source's velocities through unconverted",
        expected = "is not converted",
        check_converted(&|s: &Start| unit_state(&Start {
            g: 1.0,
            m: s.m.map(|m| m / (s.m[0] + s.m[1] + s.m[2])),
            ..s.clone()
        }))
    );

    /// A `g` next to 1, or 2, is one import converts, and the same number carried to dispatch is refused; the rescale
    /// records it, so the source's own units reach `back` and never a `SimUniforms`.
    #[test]
    fn units_refusal_import_takes_what_dispatch_refuses() {
        let one = 1.0_f64;
        for g in [2.0, one.next_down(), one.next_up()] {
            let imported = import(&start(g, 1.0, 1.0)).unwrap();
            assert_eq!(imported.rescale.g.to_bits(), g.to_bits());
            check_refused(&counted, Field::G, &[imported.rescale.g]);
        }
        let imported = import(&start(1.0, 2.0, 1.0)).unwrap();
        assert_eq!(imported.rescale.mass, 2.0);
        check_refused(&counted, Field::MTotal, &[imported.rescale.mass]);
    }

    negative_control!(
        units_refusal_import_takes_what_dispatch_refuses,
        "a dispatch that runs the source's g as carried",
        expected = "is dispatched",
        check_refused(
            &|u: &SimUniforms, l: &Cell<u32>| counted(&SimUniforms { g: 1.0, ..*u }, l),
            Field::G,
            &[import(&start(2.0, 1.0, 1.0)).unwrap().rescale.g]
        )
    );

    /// A source that cannot be converted is refused at import, for `G` and for the mass, so neither reaches dispatch: `G`
    /// and `M` not finite and positive have no `√(GM)`.
    fn check_unconvertible(convert: &Convert) {
        for bad in [0.0, -1.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert!(
                convert(&start(bad, 1.0, 1.0)).is_err(),
                "G = {bad} is not refused at import"
            );
            assert!(
                convert(&start(1.0, bad, 1.0)).is_err(),
                "M = {bad} is not refused at import"
            );
        }
    }

    #[test]
    fn units_refusal_import_refuses_unconvertible() {
        check_unconvertible(&unit_state);
    }

    negative_control!(
        units_refusal_import_refuses_unconvertible,
        "an import that reads a bad G as 1",
        expected = "is not refused at import",
        check_unconvertible(&|s: &Start| unit_state(&Start {
            g: 1.0,
            ..s.clone()
        }))
    );
}
