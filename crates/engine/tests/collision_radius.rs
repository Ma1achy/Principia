//! The collision threshold dispatch hands the kernel (`engine::dispatch::validate::Validated::collision_radius`;
//! integrator_contract Part 7; TASK-M3-09):
//! - `dispatch_collision_radius`: an accepted sim key's threshold is its own `r_coll`'s, `r_coll²` rounded once to f32,
//!   at the default, at another value and at `r_coll = 0`, and a run under it collides where its IC starts inside
//!   `r_coll`.
//! - `dispatch_collision_threshold_finite`: an `r_coll` whose square rounded to f32 is `+∞` is refused with its reason,
//!   at the exact edge, where the f64 square is the midpoint between `f32::MAX` and `2¹²⁸` and rounds up, and above it;
//!   the `r_coll` one below the edge is accepted with the threshold `f32::MAX` (gpu_determinism_note rule 4).
//! - `exact_collision_refused`: a start whose pair meets head-on, the Mikkola–Hietarinta chart's every pixel, ends in
//!   a collision under the default `r_coll` (the reason `r_coll = 0` is needed); at `r_coll = 0`, at f64 to horizon 5
//!   from 9 pixels of the chart's window, no occupant (Heggie, Aarseth–Zare, logH, each × RK4) ends `bounded` or
//!   `escape`: each ends `sim_failed` or `running`, so the preset is refused (`marchable`). The refusal lifts, and this
//!   test fails, the day one occupant passes a pixel. Control: a start with no head-on pair (the fixed-`k` chart at
//!   `k = 0.4`, one pixel) ends `bounded` or `escape` under each of them.
//!
//! **Domain** (pitfalls §10): the sim key's value handed through; the detector's own tests are kernel's `collision.rs`.

use engine::chart_authoring::fixed_k::FixedKPreset;
use engine::chart_authoring::mikkola_hietarinta::MikkolaHietarintaPreset;
use engine::contract::sim_uniforms::{dt_macro_for, SimUniforms};
use engine::dispatch::validate::{validate, DispatchError, Validated};
use kernel::chart::Chart;
use kernel::decode::Ic;
use kernel::detect::collision::CollisionRadius;
use kernel::detect::escape_rule::DefaultRule;
use kernel::driver::march::march_detecting;
use kernel::driver::march::march_rule;
use kernel::driver::march::Pair;
use kernel::generated::links::Defaults;
use kernel::occupant::kdk::Kdk;
use kernel::occupant::rk4::Rk4;
use kernel::payload::{
    sd_state, tm_t_end_step, STATE_BOUNDED, STATE_COLLISION, STATE_ESCAPE, STATE_RUNNING,
    STATE_SIM_FAILED,
};
use kernel::regularisation::az::AarsethZare;
use kernel::regularisation::heggie::Heggie;
use kernel::regularisation::logh::LogH;
use kernel::regularisation::Composed;
use kernel::stage::survey::{FieldAz, FieldLogH, FieldValues};
use validation::negative_control;

/// The threshold `radius` gives an accepted sim key is `r_coll`'s, at three values of `r_coll`, and a run from an IC
/// with bodies 0 and 1 `5·10⁻⁴` apart collides at step 0 under the default.
fn check_radius(radius: fn(&Validated) -> CollisionRadius) {
    for r_coll in [SimUniforms::default().r_coll, 0.25, 0.0] {
        let v = validate(&SimUniforms {
            r_coll,
            ..SimUniforms::default()
        })
        .expect("an r_coll that is finite and not negative is accepted");
        assert_eq!(
            radius(&v).squared(),
            (r_coll * r_coll) as f32,
            "the threshold handed the kernel is not r_coll = {r_coll}'s"
        );
    }
    let v = validate(&SimUniforms::default()).expect("the default sim key is accepted");
    let ic = Ic {
        m: [1.0 / 3.0; 3],
        r: [[-0.00025, -0.3], [0.00025, -0.3], [0.0, 0.6]],
        p: [[0.0; 2]; 3],
    };
    let out = march_detecting::<Kdk, f64>(
        &ic,
        &validation::drift::grid::<Kdk, _>(&v.wrapper_uniforms_f64()),
        radius(&v),
        false,
        u32::MAX,
    );
    assert_eq!(
        (sd_state(out.packed_a), tm_t_end_step(out.times)),
        (STATE_COLLISION, 0),
        "an IC inside the default r_coll does not collide at step 0"
    );
}

#[test]
fn dispatch_collision_radius() {
    check_radius(Validated::collision_radius);
}

negative_control!(
    dispatch_collision_radius,
    "a threshold that is not the sim key's",
    expected = "is not r_coll",
    check_radius(|_| CollisionRadius::none())
);

/// The rule under test: the threshold dispatch hands the kernel for `u`, or its refusal.
type Rule = fn(&SimUniforms) -> Result<CollisionRadius, DispatchError>;

/// An `r_coll` whose f32 square is `+∞` is refused with its reason, never handed the kernel; the one below the edge is
/// accepted with a finite threshold.
fn check_finite(rule: Rule) {
    let with = |r_coll: f64| {
        rule(&SimUniforms {
            r_coll,
            ..SimUniforms::default()
        })
    };
    // √(2¹²⁸ − 2¹⁰³), correctly rounded: its f64 square is exactly the midpoint between f32::MAX and 2¹²⁸, which rounds
    // to even, 2¹²⁸, +∞ in f32.
    let edge = (2f64.powi(128) - 2f64.powi(103)).sqrt();
    assert_eq!(
        edge * edge,
        2f64.powi(128) - 2f64.powi(103),
        "the fixture's square is not the midpoint"
    );
    assert_eq!(
        with(edge.next_down()).map(|c| c.squared()),
        Ok(f32::MAX),
        "the r_coll below the edge is not accepted at f32::MAX"
    );
    for r_coll in [edge, 2f64.powi(64), 1e100, f64::MAX] {
        assert_eq!(
            with(r_coll),
            Err(DispatchError::CollisionThreshold { r_coll }),
            "r_coll = {r_coll:e}, whose f32 square is +inf, is not refused"
        );
    }
}

#[test]
fn dispatch_collision_threshold_finite() {
    check_finite(|u| validate(u).map(|v| v.collision_radius()));
}

negative_control!(
    dispatch_collision_threshold_finite,
    "a dispatch that refuses only an r_coll not finite or negative",
    expected = "is not refused",
    check_finite(|u| {
        if u.r_coll.is_finite() && u.r_coll >= 0.0 {
            Ok(CollisionRadius::from_r_coll(u.r_coll))
        } else {
            Err(DispatchError::CollisionRadius { r_coll: u.r_coll })
        }
    })
);

/// Dispatch's collision radius on the sim key and at the start.
/// - `lookup_t0_collision_dispatch`: a looked-up IC with bodies within the default `r_coll`, entered
///   in an arbitrary gauge (scaled, rotated, translated, boosted), is not rejected by lookup, reaches dispatch under
///   the validated default sim key and its own threshold, and is labelled `collision` with the pair inside, at
///   `t_end_step = 0`, having taken no step.
///   -, "`r_coll` a recorded parameter carried on every output" (`r_coll_on_the_sim_key`): two sim keys
///   that differ only in `r_coll` have different sim-key bytes, and each hands the kernel its own threshold.
///
/// **Domain** (pitfalls §10): one IC, held fixed; the march is KDK at f64 and takes no step.
mod dispatch_collision {
    use engine::contract::sim_uniforms::SimUniforms;
    use engine::dispatch::validate::{validate, Validated};
    use kernel::decode::{decode, Ic};
    use kernel::detect::t0::t0;
    use kernel::driver::march::march_detecting;
    use kernel::encode::encode;
    use kernel::generated::links::Defaults;
    use kernel::occupant::kdk::Kdk;
    use kernel::payload::{sd_detail, sd_state, tm_t_end_step, STATE_COLLISION};
    use validation::negative_control;

    /// The f64 distance of each pair `k` of `r` by the map: pair 0 = (1, 2), pair 1 = (2, 0), pair 2 = (0, 1).
    fn dist(r: &[[f64; 2]; 3]) -> [f64; 3] {
        let d = |a: usize, b: usize| (r[a][0] - r[b][0]).hypot(r[a][1] - r[b][1]);
        [d(1, 2), d(2, 0), d(0, 1)]
    }

    /// The lookup fixture: bodies 1 and 2 `4·10⁻⁴` apart near `I = 1` (pair 0), body 0 far, then put in another gauge:
    /// scaled by `2.5`, rotated by `0.7` rad, translated by `(4, −3)` and boosted by `(0.3, −0.2)`.
    fn fixture() -> Ic<f64> {
        let m = [1.0 / 3.0; 3];
        let r0 = [[1.4, 0.0], [-0.7, 0.0002], [-0.7, -0.0002]];
        let p0 = [[0.0, 0.1], [0.05, -0.05], [-0.05, -0.05]];
        let (s, th, a, u) = (2.5_f64, 0.7_f64, [4.0, -3.0], [0.3, -0.2]);
        let rot = |q: [f64; 2]| {
            [
                th.cos() * q[0] - th.sin() * q[1],
                th.sin() * q[0] + th.cos() * q[1],
            ]
        };
        let r = r0.map(|q| {
            let v = rot(q);
            [s * v[0] + a[0], s * v[1] + a[1]]
        });
        let mut p = p0.map(|q| {
            let v = rot(q);
            [v[0] / s.sqrt(), v[1] / s.sqrt()]
        });
        for (k, q) in p.iter_mut().enumerate() {
            q[0] += m[k] * u[0];
            q[1] += m[k] * u[1];
        }
        Ic { m, r, p }
    }

    /// The fixture entered via lookup (encode, not clamped), decoded, and dispatched under the validated sim key `v`, its
    /// loop and its threshold: the decoded IC has exactly one pair within the sim key's `r_coll`, the t = 0 pass labels it
    /// `collision` with that pair, and the run stores `collision`, that pair, `t_end_step = 0` and no substep.
    fn check_dispatch(v: &Validated) {
        let r_coll = SimUniforms::default().r_coll;
        let entered = encode::<Defaults, f64>(&fixture());
        assert!(
            !entered.report.lookup_clamped(),
            "lookup rejected bodies within r_coll"
        );
        let dec = decode::<Defaults, f64>(&entered.z);
        assert!(
            dec.degenerate.is_none(),
            "the looked-up IC decoded degenerate"
        );
        let d = dist(&dec.ic.r);
        let inside: Vec<usize> = (0..3).filter(|&k| d[k] < r_coll).collect();
        assert_eq!(
            inside.len(),
            1,
            "fixture: not one pair within r_coll: {d:?}"
        );
        let pair = inside[0] as u32;
        let label = t0(&dec.ic, dec.degenerate, &v.collision_radius());
        assert_eq!(
            (label.state, label.detail),
            (STATE_COLLISION, pair),
            "the looked-up IC is not a t = 0 collision at dispatch"
        );
        let out = march_detecting::<Kdk, f64>(
            &dec.ic,
            &validation::drift::grid::<Kdk, _>(&v.wrapper_uniforms_f64()),
            v.collision_radius(),
            false,
            u32::MAX,
        );
        assert_eq!(
            (
                sd_state(out.packed_a),
                sd_detail(out.packed_a),
                tm_t_end_step(out.times),
                out.total_substeps
            ),
            (STATE_COLLISION, pair, 0, 0),
            "the dispatched lookup is not labelled collision at t_end_step = 0"
        );
    }

    #[test]
    fn lookup_t0_collision_dispatch() {
        check_dispatch(
            &validate(&SimUniforms::default()).expect("the default sim key is accepted"),
        );
    }

    negative_control!(
        lookup_t0_collision_dispatch,
        "a dispatch whose sim key refuses to regularise (r_coll = 0) marches the lookup on",
        expected = "is not a t = 0 collision at dispatch",
        check_dispatch(
            &validate(&SimUniforms {
                r_coll: 0.0,
                ..SimUniforms::default()
            })
            .expect("r_coll = 0 is accepted")
        )
    );

    /// The default sim key and one whose `r_coll` is `alt`, otherwise equal: their sim-key bytes differ, and each validated
    /// key's threshold is its own `r_coll`'s square, rounded once to f32.
    fn check_key(alt: f64) {
        let base = SimUniforms::default();
        let other = SimUniforms {
            r_coll: alt,
            ..base
        };
        assert_ne!(
            base.sim_key_bytes(),
            other.sim_key_bytes(),
            "a sim key differing only in r_coll has the same bytes"
        );
        for u in [base, other] {
            let v = validate(&u).expect("the sim key is accepted");
            assert_eq!(
                v.collision_radius().squared(),
                (u.r_coll * u.r_coll) as f32,
                "the threshold handed the kernel is not its sim key's r_coll"
            );
        }
    }

    #[test]
    fn r_coll_on_the_sim_key() {
        check_key(2e-3);
    }

    negative_control!(
        r_coll_on_the_sim_key,
        "a known answer: the same r_coll is not a different key",
        expected = "has the same bytes",
        check_key(SimUniforms::default().r_coll)
    );

    /// Dispatch accepts the slider's tiny and large `r_coll` (Part 7, "all valid") and hands the kernel a threshold under
    /// which an IC within `r_coll` is `collision` at t = 0: two coincident-in-f32 bodies at every tiny positive `r_coll`
    /// (one pair), every pair of the lookup fixture at a large one (`detail = 3`).
    fn check_extremes(rule: fn(&SimUniforms) -> Validated) {
        let with = |r_coll: f64| {
            rule(&SimUniforms {
                r_coll,
                ..SimUniforms::default()
            })
        };
        let m = [1.0 / 3.0; 3];
        for r_coll in [1e-20, 1e-30, f64::MIN_POSITIVE] {
            let r = [[0.5, 0.0], [0.5 + r_coll / 4.0, 0.0], [-0.5, 0.0]];
            let x = Ic {
                m,
                r,
                p: [[0.0; 2]; 3],
            };
            assert!(dist(&x.r)[2] < r_coll, "fixture: pair 2 not within r_coll");
            let label = t0(&x, None, &with(r_coll).collision_radius());
            assert_eq!(
                (label.state, label.detail),
                (STATE_COLLISION, 2),
                "pair 2 within r_coll = {r_coll:e} is not a t = 0 collision at dispatch"
            );
        }
        for r_coll in [1e10, 1e18] {
            let v = with(r_coll);
            assert!(
                v.collision_radius().squared().is_finite(),
                "the threshold of r_coll = {r_coll:e} is not finite"
            );
            let label = t0(&fixture(), None, &v.collision_radius());
            assert_eq!(
                (label.state, label.detail),
                (STATE_COLLISION, 3),
                "every pair within r_coll = {r_coll:e} is not a triple collision at dispatch"
            );
        }
    }

    #[test]
    fn dispatch_r_coll_extremes() {
        check_extremes(|u| validate(u).expect("the sim key is accepted"));
    }

    negative_control!(
        dispatch_r_coll_extremes,
        "a dispatch that hands the kernel r_coll = 0 for every r_coll below 10⁻¹⁹",
        expected = "is not a t = 0 collision at dispatch",
        check_extremes(|u| {
            let r_coll = if u.r_coll < 1e-19 { 0.0 } else { u.r_coll };
            validate(&SimUniforms { r_coll, ..*u }).expect("the sim key is accepted")
        })
    );
}

/// The state each of the three regularised occupants ends in from `ic` at f64, horizon 5, under `r_coll`.
fn ends(ic: &Ic<f64>, r_coll: f64) -> [u32; 3] {
    let v = validate(&SimUniforms {
        t_horizon: 5.0,
        dt_macro: dt_macro_for(5.0),
        r_coll,
        ..SimUniforms::default()
    })
    .expect("the key is accepted");
    let march = |ic: &Ic<f64>| {
        let (u, r) = (v.wrapper_uniforms_f64(), v.collision_radius());
        [
            state_of::<Composed<Rk4, Heggie<FieldValues>>>(ic, &u, r),
            state_of::<Composed<Rk4, AarsethZare<FieldAz>>>(ic, &u, r),
            state_of::<Composed<Rk4, LogH<FieldLogH>>>(ic, &u, r),
        ]
    };
    march(ic)
}

fn state_of<A: Pair>(
    ic: &Ic<f64>,
    u: &kernel::driver::march::WrapperUniforms<f64>,
    r: CollisionRadius,
) -> u32 {
    sd_state(
        march_rule::<A, f64, DefaultRule<f64>>(
            ic,
            &validation::drift::grid::<A, _>(u),
            r,
            false,
            u32::MAX,
        )
        .packed_a,
    )
}

/// How many of `starts`' marches end `bounded` or `escape` under `r_coll`, over the three occupants.
fn passes(starts: &[Ic<f64>], r_coll: f64) -> usize {
    starts
        .iter()
        .flat_map(|ic| ends(ic, r_coll))
        .filter(|s| matches!(*s, STATE_BOUNDED | STATE_ESCAPE))
        .count()
}

fn check_exact_collision(starts: &[Ic<f64>]) {
    let preset = MikkolaHietarintaPreset::equal();
    let collinear: Vec<Ic<f64>> = [1.0 / 6.0, 0.5, 5.0 / 6.0]
        .into_iter()
        .flat_map(|u| {
            [1.0 / 6.0, 0.5, 5.0 / 6.0].map(|v| preset.chart().decode::<Defaults, f64>(u, v).ic)
        })
        .collect();
    for ic in &collinear {
        assert!(
            ends(ic, 1e-3).iter().all(|s| matches!(*s, STATE_COLLISION)),
            "a collinear start does not end in a collision under the default r_coll"
        );
        assert!(
            ends(ic, 0.0)
                .iter()
                .all(|s| matches!(*s, STATE_SIM_FAILED | STATE_RUNNING)),
            "an occupant ends a collinear start at r_coll = 0 somewhere other than sim_failed or running"
        );
    }
    let n = passes(starts, 0.0);
    println!(
        "exact_collision_refused: {n} of {} marches pass",
        3 * starts.len()
    );
    assert!(
        n == 0,
        "{n} marches pass an exact collision: lift the preset's refusal"
    );
    assert!(preset.marchable().is_err());
}

#[test]
fn exact_collision_refused() {
    let at_rest = FixedKPreset::equal(0.4).chart();
    let mover = at_rest.decode::<Defaults, f64>(1.0 / 3.0, 0.8).ic;
    // The control's own starts pass, so the count above can see a pass.
    assert!(
        passes(&[mover], 0.0) > 0,
        "the control start does not pass: the count cannot see a pass"
    );
    let preset = MikkolaHietarintaPreset::equal();
    let collinear: Vec<Ic<f64>> = [1.0 / 6.0, 0.5, 5.0 / 6.0]
        .into_iter()
        .flat_map(|u| {
            [1.0 / 6.0, 0.5, 5.0 / 6.0].map(|v| preset.chart().decode::<Defaults, f64>(u, v).ic)
        })
        .collect();
    check_exact_collision(&collinear);
}

negative_control!(
    exact_collision_refused,
    "a start with no head-on pair in the place of the collinear ones",
    expected = "marches pass an exact collision",
    {
        let mover = FixedKPreset::equal(0.4)
            .chart()
            .decode::<Defaults, f64>(1.0 / 3.0, 0.8)
            .ic;
        check_exact_collision(&[mover])
    }
);
