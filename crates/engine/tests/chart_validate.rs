//! The CPU validation pass's view-level check (`engine::chart_validate`; chart_reference §0.6, §5.2; dd_decoder §3.7;
//! R-25, R-124; REQ-CHART-031):
//! - `forbids_energy_normalisation_lz_e`: a view combining `(L_z, E)` with an `E*` override is refused, for `Some(0)`
//!   and `Some(−0)` as for any other `Some(E*)`, finite or not, and the refusal names the flag; `None` passes.
//! - `forbids_energy_normalisation_lz_k`: the same for `(L_z, K)`.
//! - `forbids_energy_normalisation_allowing_chart`: a chart that allows `η_E`, the latent chart, passes every finite
//!   `E*` and `None`, and a non-finite `E*` is refused as such (dd_decoder §3.7, "the view's finite value").

use engine::chart_validate::{validate_view, Refusal};
use kernel::chart::invariant::Invariant;
use kernel::chart::{Chart, InvariantLE, InvariantLK, Latent};
use validation::negative_control;

/// The targets every check runs: `0`, `−0`, ordinary bound and unbound energies, the extremes, and the non-finite.
const TARGETS: [f64; 12] = [
    0.0,
    -0.0,
    -0.192,
    0.5,
    -1e-300,
    f64::MIN_POSITIVE,
    1e300,
    -1e300,
    f64::MAX,
    f64::NAN,
    f64::INFINITY,
    f64::NEG_INFINITY,
];

/// A validation pass under check.
type Pass<C> = fn(&C, Option<f64>) -> Result<(), Refusal>;

/// Every `Some(E*)` with a forbidding chart is refused, naming the chart and the flag; `None` passes.
fn check_forbidding<C: Chart>(pass: Pass<C>, chart: &C) {
    let name = chart.name();
    assert!(chart.forbids_energy_normalisation(), "{name} allows η_E");
    assert_eq!(pass(chart, None), Ok(()), "{name} with E* off is refused");
    for e in TARGETS {
        match pass(chart, Some(e)) {
            Err(Refusal::ForbidsEnergyNormalisation { chart: c, e_star }) => {
                assert_eq!(c, name, "the refusal names another chart");
                assert_eq!(
                    e_star.to_bits(),
                    e.to_bits(),
                    "the refusal names another E*"
                );
                let text = Refusal::ForbidsEnergyNormalisation { chart: c, e_star }.to_string();
                assert!(
                    text.contains(name) && text.contains("forbids energy normalisation"),
                    "the refusal's message: {text}"
                );
            }
            other => panic!("{name} with Some({e:e}) is not refused for the flag: {other:?}"),
        }
    }
}

fn invariant() -> Invariant<f64> {
    Invariant {
        z_cfg: [0.3, -0.5],
        z_mass: [0.7, -0.4],
        k_max: 1.0,
        gamma_k: 2.0,
    }
}

#[test]
fn forbids_energy_normalisation_lz_e() {
    check_forbidding(validate_view, &InvariantLE(invariant()));
}

/// A pass that reads `Some(0)` as "off", the R-25 hazard.
#[cfg(feature = "controls")]
fn zero_is_off<C: Chart>(chart: &C, e: Option<f64>) -> Result<(), Refusal> {
    match e {
        Some(0.0) => Ok(()),
        other => validate_view(chart, other),
    }
}

negative_control!(
    forbids_energy_normalisation_lz_e,
    "a pass reading Some(0) as off lets (L_z, E) with E* = 0 through",
    expected = "with Some(0e0) is not refused",
    check_forbidding(zero_is_off, &InvariantLE(invariant()))
);

#[test]
fn forbids_energy_normalisation_lz_k() {
    check_forbidding(validate_view, &InvariantLK(invariant()));
}

/// A pass that refuses only a non-finite target, ignoring the flag.
#[cfg(feature = "controls")]
fn flag_ignored<C: Chart>(chart: &C, e: Option<f64>) -> Result<(), Refusal> {
    match e {
        Some(x) if !x.is_finite() => validate_view(chart, e),
        _ => Ok(()),
    }
}

negative_control!(
    forbids_energy_normalisation_lz_k,
    "a pass ignoring the flag lets (L_z, K) with a finite E* through",
    expected = "is not refused for the flag",
    check_forbidding(flag_ignored, &InvariantLK(invariant()))
);

/// A chart that allows `η_E` passes `None` and every finite `E*`, and refuses each non-finite one as such.
fn check_allowing<C: Chart>(pass: Pass<C>, chart: &C) {
    let name = chart.name();
    assert!(!chart.forbids_energy_normalisation(), "{name} forbids η_E");
    assert_eq!(pass(chart, None), Ok(()), "{name} with E* off is refused");
    for e in TARGETS {
        let got = pass(chart, Some(e));
        if e.is_finite() {
            assert_eq!(got, Ok(()), "{name} with the finite E* = {e:e} is refused");
        } else {
            assert!(
                matches!(&got, Err(Refusal::NonFiniteTarget { chart: c, e_star })
                    if c == name && e_star.to_bits() == e.to_bits()),
                "{name} with the non-finite E* = {e} is not refused as such: {got:?}"
            );
        }
    }
}

fn latent() -> Latent<f64> {
    Latent {
        z0: [0.1; 8],
        q1: [0.0; 8],
        q2: [0.0; 8],
    }
}

#[test]
fn forbids_energy_normalisation_allowing_chart() {
    check_allowing(validate_view, &latent());
}

/// A pass that refuses every target, as if every chart forbade `η_E`.
#[cfg(feature = "controls")]
fn every_target_refused<C: Chart>(chart: &C, e: Option<f64>) -> Result<(), Refusal> {
    match e {
        None => Ok(()),
        Some(e_star) => Err(Refusal::ForbidsEnergyNormalisation {
            chart: chart.name().to_owned(),
            e_star,
        }),
    }
}

negative_control!(
    forbids_energy_normalisation_allowing_chart,
    "a pass refusing every target refuses the latent chart's finite E*",
    expected = "with the finite E* = 0e0 is refused",
    check_allowing(every_target_refused, &latent())
);

/// Charts that forbid energy normalisation, over fixed and random targets.
/// Each test has a registered negative control naming the panic it expects: a pass reading the old
/// docs' "non-zero `E*`" (letting `Some(0)` through), and a pass refusing every target on every chart.
mod forbidden_energy_normalisation {
    use engine::chart_validate::{validate_view, Refusal};
    use kernel::chart::invariant::Invariant;
    use kernel::chart::{Chart, InvariantLE, InvariantLK, Latent};
    use validation::decode_f32_eps::SplitMix;
    use validation::negative_control;

    /// A validation pass under check.
    type Pass<C> = fn(&C, Option<f64>) -> Result<(), Refusal>;

    /// The targets: zero of both signs, the chart's own energies at `U = u_pot`, and 200 random finite ones.
    fn targets(u_pot: f64, k_max: f64, seed: u64) -> Vec<f64> {
        let mut rng = SplitMix::new(seed);
        let mut out = vec![0.0, -0.0, u_pot, u_pot + k_max, u_pot + k_max / 4.0, 1e-12];
        for _ in 0..200 {
            let x = f64::from(rng.uniform(-1.0, 1.0));
            let scale = 10f64.powi((rng.next_u64() % 13) as i32 - 6);
            out.push(x * scale);
        }
        out
    }

    fn charts() -> Vec<Invariant<f64>> {
        vec![
            Invariant {
                z_cfg: [0.0, 0.0],
                z_mass: [0.0, 0.0],
                k_max: 1.0,
                gamma_k: 2.0,
            },
            Invariant {
                z_cfg: [1.8, 0.4],
                z_mass: [-1.0, 1.2],
                k_max: 0.25,
                gamma_k: 1.0,
            },
            Invariant {
                z_cfg: [-2.5, -1.75],
                z_mass: [1.5, 1.5],
                k_max: 7.0,
                gamma_k: 3.5,
            },
        ]
    }

    fn check_refuses<C: Chart>(pass: Pass<C>, chart: &C, seed: u64) {
        let name = chart.name().to_owned();
        assert_eq!(
            pass(chart, None),
            Ok(()),
            "{name}: E* off (None) is refused"
        );
        for e in targets(-0.192, 1.0, seed) {
            match pass(chart, Some(e)) {
                Err(Refusal::ForbidsEnergyNormalisation { chart: c, e_star }) => {
                    assert_eq!(c, name, "the refusal names {c}, not {name}");
                    assert_eq!(
                        e_star.to_bits(),
                        e.to_bits(),
                        "the refusal names E* = {e_star}, not {e}"
                    );
                }
                other => panic!(
                    "{name} with the override Some({e:e}) is not refused for the flag: {other:?}"
                ),
            }
        }
    }

    fn check_both(le: Pass<InvariantLE<f64>>, lk: Pass<InvariantLK<f64>>) {
        for (i, c) in charts().into_iter().enumerate() {
            check_refuses(le, &InvariantLE(c), 0x212 + i as u64);
            check_refuses(lk, &InvariantLK(c), 0x2120 + i as u64);
        }
    }

    #[test]
    fn refuses_every_override() {
        check_both(validate_view, validate_view);
    }

    /// The old docs' reading: only a non-zero `E*` is an override.
    #[cfg(feature = "controls")]
    fn non_zero_only<C: Chart>(chart: &C, e: Option<f64>) -> Result<(), Refusal> {
        validate_view(chart, e.filter(|x| *x != 0.0))
    }

    negative_control!(
        refuses_every_override,
        "A pass that lets Some(0) through, the docs' old 'non-zero E*', breaks the energy-normalisation rule",
        expected = "with the override Some(0e0) is not refused",
        check_both(non_zero_only, non_zero_only)
    );

    fn latent() -> Latent<f64> {
        Latent {
            z0: [0.2, -0.1, 0.0, 0.3, 0.1, 0.0, 0.4, -0.2],
            q1: [0.0; 8],
            q2: [0.0; 8],
        }
    }

    fn check_accepts(pass: Pass<Latent<f64>>) {
        let chart = latent();
        assert!(
            !chart.forbids_energy_normalisation(),
            "the latent chart forbids η_E"
        );
        assert_eq!(
            pass(&chart, None),
            Ok(()),
            "the latent chart with E* off is refused"
        );
        for e in targets(-0.192, 1.0, 0x2121) {
            assert_eq!(
                pass(&chart, Some(e)),
                Ok(()),
                "the latent chart, which allows η_E, refuses the finite target Some({e:e})"
            );
        }
    }

    #[test]
    fn allowing_chart_accepts() {
        check_accepts(validate_view);
    }

    /// A pass refusing every target on every chart.
    #[cfg(feature = "controls")]
    fn refuse_all<C: Chart>(chart: &C, e: Option<f64>) -> Result<(), Refusal> {
        match e {
            None => Ok(()),
            Some(e_star) => Err(Refusal::ForbidsEnergyNormalisation {
                chart: chart.name().to_owned(),
                e_star,
            }),
        }
    }

    negative_control!(
        allowing_chart_accepts,
        "A pass refusing every Some on every chart refuses the latent chart's targets",
        expected = "which allows η_E, refuses the finite target",
        check_accepts(refuse_all)
    );
}

/// The Chart builder's preview over a chart (`engine::chart_preview`): the forbidden share of a view, the boundary's
/// constraints, Euclid's triple and the quick render.
mod chart_preview {
    use engine::chart_preview::{
        build, count, describe, euclid_triple, explain, failed_constraints, forbidden_grid,
        kept_range, quick_render, square_failures, warns_in_square, Axis, Composition, Count,
        Draft, PairMap, Warp,
    };
    use engine::contract::sim_config::{Latent as Z, Window};
    use kernel::chart::mixed::{Alpha, ZMu1};
    use kernel::chart::{Chart, Constraint, Mixed, ValidationResult};
    use ledger::constants::BURRAU_VIEW_HALF;
    use validation::negative_control;

    const FROZEN: Z = [0.4, -0.3, 0.2, -0.1, 0.3, 0.15, 0.0, -0.4];
    /// `α` spans `[0.25, 3.0]` against its domain `[0, π/2]`: the top of the square is outside the chart.
    const ALPHA: [f64; 2] = [0.25, 3.0];
    const SIDE: usize = 64;

    fn mixed() -> Mixed<ZMu1, Alpha, f64> {
        Mixed::new(FROZEN, [-1.0, 1.0], ALPHA)
    }

    /// A counter of the cells a chart forbids over the whole square.
    type Counter = fn(&dyn Fn(f64, f64) -> ValidationResult) -> Count;

    fn every_failure(validate: &dyn Fn(f64, f64) -> ValidationResult) -> Count {
        count(&forbidden_grid(&Window::SQUARE, [SIDE, SIDE], validate))
    }

    /// Only a `Reject` is a failure; a `Clamp` or a `Project` passes.
    #[cfg(feature = "controls")]
    fn rejects_only(validate: &dyn Fn(f64, f64) -> ValidationResult) -> Count {
        let valid = |u: f64, v: f64| match validate(u, v) {
            ValidationResult::Reject { failed } => ValidationResult::Reject { failed },
            _ => ValidationResult::Valid,
        };
        every_failure(&valid)
    }

    /// The share of the square past `α`'s domain `[0, π/2]` is the rows whose centre `v` puts `α` above `π/2`, counted
    /// apart from the grid helper: `α(v) = 0.25 + 2.75 v`.
    fn rows_past_domain() -> usize {
        let top = std::f64::consts::FRAC_PI_2;
        (0..SIDE)
            .filter(|j| ALPHA[0] + (ALPHA[1] - ALPHA[0]) * ((*j as f64 + 0.5) / SIDE as f64) > top)
            .count()
    }

    fn check_forbidden(counter: Counter) {
        // A region cut by hand: the left quarter of the square, 4 of 16 columns.
        let hand = |u: f64, _: f64| {
            if u < 0.25 {
                ValidationResult::Reject {
                    failed: Constraint::AxisDomain,
                }
            } else {
                ValidationResult::Valid
            }
        };
        let got = count(&forbidden_grid(&Window::SQUARE, [16, 16], hand));
        assert_eq!(
            got,
            Count {
                forbidden: 64,
                total: 256
            },
            "a quarter of the grid is cut by hand"
        );
        let chart = mixed();
        let got = counter(&|u, v| chart.validate(u, v));
        assert_eq!(got.total, SIDE * SIDE);
        assert_eq!(
            got.forbidden,
            SIDE * rows_past_domain(),
            "the cells the chart forbids are the rows whose α is past its domain"
        );
        assert!(got.fraction() > 0.0 && got.fraction() < 1.0);
    }

    #[test]
    fn forbidden_fraction() {
        check_forbidden(every_failure);
    }

    negative_control!(
        forbidden_fraction,
        "a count of rejections alone misses the cells a chart clamps",
        expected = "the cells the chart forbids are the rows whose α is past its domain",
        check_forbidden(rejects_only)
    );

    fn check_boundary(grid_of: &dyn Fn() -> Vec<Option<Constraint>>) {
        let named = failed_constraints(&grid_of());
        assert_eq!(
            named,
            vec![Constraint::AxisDomain],
            "the boundary names the constraint the failing cells failed"
        );
        assert_eq!(describe(named[0]), "each axis inside its domain");
    }

    #[test]
    fn boundary_names_the_failed_constraint() {
        let chart = mixed();
        check_boundary(&|| forbidden_grid(&Window::SQUARE, [8, 8], |u, v| chart.validate(u, v)));
    }

    negative_control!(
        boundary_names_the_failed_constraint,
        "a grid that fails nothing names no constraint",
        expected = "the boundary names the constraint the failing cells failed",
        check_boundary(&|| forbidden_grid(&Window::SQUARE, [8, 8], |_, _| ValidationResult::Valid))
    );

    /// A triple rule that checks lowest terms and `m > n` but not the parity of `m − n`.
    #[cfg(feature = "controls")]
    fn without_parity(m: u32, n: u32) -> Option<[u64; 3]> {
        let (a, b) = (u64::from(m), u64::from(n));
        (m > n && n > 0 && kernel::burrau::gcd(m, n) == 1).then_some([
            a * a - b * b,
            2 * a * b,
            a * a + b * b,
        ])
    }

    fn check_triple(triple: fn(u32, u32) -> Option<[u64; 3]>) {
        assert_eq!(triple(2, 1), Some([3, 4, 5]));
        assert_eq!(triple(3, 2), Some([5, 12, 13]));
        assert_eq!(triple(4, 2), None, "m and n share a factor");
        assert_eq!(triple(2, 2), None, "n is not below m");
        assert_eq!(
            triple(3, 1),
            None,
            "m − n is even: the triple is not primitive"
        );
    }

    #[test]
    fn euclid_triple_is_primitive_only() {
        check_triple(euclid_triple);
    }

    negative_control!(
        euclid_triple_is_primitive_only,
        "a rule that skips the parity of m − n accepts (3, 1)",
        expected = "the triple is not primitive",
        check_triple(without_parity)
    );

    fn latent_draft(a: usize, b: usize) -> Draft {
        let unit = |k: usize| {
            let mut q = [0.0; 8];
            q[k] = 1.0;
            q
        };
        Draft {
            axes: [Axis::Latent(unit(a)), Axis::Latent(unit(b))],
            composition: Composition::default(),
            z0: FROZEN,
        }
    }

    fn check_build(draft: &Draft, hidden: Option<usize>) {
        let built = build(draft, false);
        match hidden {
            Some(n) => {
                let built = built.unwrap_or_else(|e| panic!("the draft is refused: {e}"));
                assert_eq!(built.hidden.len(), n, "the hidden directions");
                assert!(!built.nonlinear, "two latent axes are the affine slice");
            }
            None => assert!(built.is_err(), "the draft is built, and must be refused"),
        }
    }

    #[test]
    fn two_latent_axes_build_and_parallel_ones_are_refused() {
        check_build(&latent_draft(0, 1), Some(6));
        check_build(&latent_draft(2, 2), None);
    }

    negative_control!(
        two_latent_axes_build_and_parallel_ones_are_refused,
        "a draft of two parallel directions is expected to build",
        expected = "the draft is refused",
        check_build(&latent_draft(2, 2), Some(6))
    );

    fn physical(quantity: &str) -> Axis {
        Axis::Physical {
            quantity: quantity.into(),
            range: [0.0, 1.0],
        }
    }

    /// What `explain` says of `draft`: the refusal's name, or the labels joined.
    fn said(draft: &Draft) -> String {
        match explain(draft) {
            Ok(labels) => labels.join(" · "),
            Err(r) => format!("{}: {}", r.name, r.text),
        }
    }

    fn check_explain(refused: &Draft, labelled: &Draft, live: &Draft, same_as: &str) {
        // The preview's draft is told apart by what is composed, bit for bit.
        assert!(!live.same(labelled), "{same_as}");
        assert_eq!(
            said(refused),
            "SameQuantity: refused: the axes α and α are one quantity"
        );
        assert_eq!(said(labelled), "CPU batch: no registered chart");
        assert_eq!(said(live), "live");
    }

    #[test]
    fn explain_names_the_refusal_and_the_label() {
        let refused = Draft {
            axes: [physical("α"), physical("α")],
            ..latent_draft(0, 1)
        };
        let mut labelled = latent_draft(0, 1);
        labelled.composition.pair_map = PairMap::Polar {
            pole_crossing: true,
        };
        let live = latent_draft(0, 1);
        check_explain(&refused, &labelled, &live, "a polar pair is the plain one");
        let mut gamma = latent_draft(0, 1);
        gamma.composition.warps[0] = Warp::Power(0.5);
        let mut next = gamma.clone();
        next.composition.warps[0] = Warp::Power(f64::from_bits(0.5f64.to_bits() + 1));
        assert!(
            gamma.same(&gamma.clone()) && !gamma.same(&next),
            "an exponent a bit off"
        );
    }

    negative_control!(
        explain_names_the_refusal_and_the_label,
        "a draft that composes a polar map is read as the plain pair",
        expected = "a polar pair is the plain one",
        check_explain(
            &Draft {
                axes: [physical("α"), physical("α")],
                ..latent_draft(0, 1)
            },
            &latent_draft(0, 1),
            &latent_draft(0, 1),
            "a polar pair is the plain one"
        )
    );

    /// `(z_μ1, α)` with `α` typed over `[0.25, 3.0]`, past its domain `[0, π/2]`, under `warp`.
    fn alpha_over(warp: Warp) -> Draft {
        let mut mu = [0.0; 8];
        mu[6] = 1.0;
        let mut draft = Draft {
            axes: [
                Axis::Latent(mu),
                Axis::Physical {
                    quantity: "α".into(),
                    range: [0.25, 3.0],
                },
            ],
            composition: Composition::default(),
            z0: FROZEN,
        };
        draft.composition.warps[1] = warp;
        draft
    }

    fn check_square(warp: Warp, fails: bool) {
        let draft = alpha_over(warp);
        let built = build(&draft, false).unwrap_or_else(|e| panic!("the draft is refused: {e}"));
        let square = square_failures(&built, 64, &|_, _| false);
        assert_eq!(
            square.failing > 0,
            fails,
            "{} of 4096 cells of the square fail",
            square.failing
        );
        assert_eq!(
            warns_in_square(&draft),
            warp != Warp::Linear,
            "only a chart with every physical axis warped warns"
        );
        let forced = square_failures(&built, 64, &|_, v| v < 0.1);
        assert!(forced.failing >= 6 * 64, "the hook forces its rows");
        assert_eq!(
            forced.first.map(|f| f.0),
            Some([0, 0]),
            "the first failing pixel in row order from the bottom-left"
        );
    }

    #[test]
    fn a_warped_physical_axis_keeps_the_square_valid_and_a_linear_one_does_not() {
        check_square(Warp::Feasibility, false);
        check_square(Warp::Linear, true);
        // No physical axis, nothing to warn of.
        assert!(!warns_in_square(&latent_draft(0, 1)));
    }

    negative_control!(
        a_warped_physical_axis_keeps_the_square_valid_and_a_linear_one_does_not,
        "a linear axis is expected to keep the square valid",
        expected = "cells of the square fail",
        check_square(Warp::Linear, false)
    );

    /// `(L_z, E)` under `warp` on both axes: a registered pair that maps its range linearly nowhere.
    fn le_draft(warp: Warp) -> Draft {
        let mut draft = Draft {
            axes: [physical("L_z"), physical("E")],
            composition: Composition::default(),
            z0: FROZEN,
        };
        draft.composition.warps = [warp, warp];
        draft
    }

    fn check_linear_le(linear_builds: bool) {
        assert_eq!(
            build(&le_draft(Warp::Linear), false).is_ok(),
            linear_builds,
            "a linear (L_z, E) draft is not the registered chart"
        );
    }

    #[test]
    fn a_linear_warp_is_refused_on_every_pair_but_the_mixed_one() {
        let default = Draft {
            composition: Composition::default(),
            ..le_draft(Warp::Linear)
        };
        assert!(build(&default, false).is_ok(), "the default warp builds");
        check_linear_le(false);
    }

    negative_control!(
        a_linear_warp_is_refused_on_every_pair_but_the_mixed_one,
        "a linear (L_z, E) draft is expected to build",
        expected = "a linear (L_z, E) draft is not the registered chart",
        check_linear_le(true)
    );

    #[test]
    fn a_reversed_or_outside_range_keeps_its_flip_or_falls_to_the_domain() {
        let top = <kernel::chart::mixed::Alpha as kernel::chart::mixed::Quantity>::DOMAIN[1];
        assert_eq!(
            kept_range("α", [1.0, 0.2], Warp::Feasibility),
            [1.0, 0.2],
            "a reversed range keeps its order"
        );
        assert_eq!(
            kept_range("α", [3.0, 0.5], Warp::Feasibility),
            [top, 0.5],
            "a reversed range past the domain is clamped end by end"
        );
        let domain = <kernel::chart::mixed::Alpha as kernel::chart::mixed::Quantity>::DOMAIN;
        assert_eq!(
            kept_range("α", [2.0, 3.0], Warp::Feasibility),
            domain,
            "a range wholly outside the domain gives the domain"
        );
    }

    negative_control!(
        a_reversed_or_outside_range_keeps_its_flip_or_falls_to_the_domain,
        "a reversed range is expected to be flipped back",
        expected = "a reversed range keeps its order",
        assert_eq!(
            kept_range("α", [1.0, 0.2], Warp::Feasibility),
            [0.2, 1.0],
            "a reversed range keeps its order"
        )
    );

    fn check_kept(alpha_clamped: bool) {
        let top = <kernel::chart::mixed::Alpha as kernel::chart::mixed::Quantity>::DOMAIN[1];
        let got = kept_range("α", [0.25, 3.0], Warp::Feasibility);
        assert_eq!(
            got == [0.25, top],
            alpha_clamped,
            "α under a warp keeps to its domain: {got:?}"
        );
        assert_eq!(kept_range("α", [0.25, 3.0], Warp::Linear), [0.25, 3.0]);
        assert_eq!(
            kept_range("z_μ1", [-5.0, 5.0], Warp::Feasibility),
            [-5.0, 5.0],
            "a quantity with no domain keeps its range"
        );
    }

    #[test]
    fn a_warp_clamps_alpha_alone() {
        check_kept(true);
    }

    negative_control!(
        a_warp_clamps_alpha_alone,
        "α is expected to keep a typed range past its domain under a warp",
        expected = "α under a warp keeps to its domain",
        check_kept(false)
    );

    /// The masses of the mass-ratio plane at every pixel of a grid over `x, y ∈ [-3, 3]` (decades): positive, summing
    /// to 1 within `tol`; `masses` is what is read at each pixel.
    fn check_masses(masses: impl Fn(f64, f64) -> [f64; 3], tol: f64) {
        for i in 0..64 {
            for j in 0..64 {
                let (x, y) = (
                    -3.0 + 6.0 * (i as f64 + 0.5) / 64.0,
                    -3.0 + 6.0 * (j as f64 + 0.5) / 64.0,
                );
                let m = masses(x, y);
                assert!(
                    m.iter().all(|&m| m > 0.0),
                    "a mass is not positive at ({x}, {y})"
                );
                assert!(
                    (m.iter().sum::<f64>() - 1.0).abs() <= tol,
                    "the masses do not sum to 1 at ({x}, {y})"
                );
            }
        }
    }

    #[test]
    fn mass_ratio_axes_give_positive_masses_summing_to_one() {
        check_masses(
            kernel::chart::mass_ratio::masses_at::<f64>,
            4.0 * f64::EPSILON,
        );
    }

    negative_control!(
        mass_ratio_axes_give_positive_masses_summing_to_one,
        "masses with the central one left at 1 are expected to sum to 1",
        expected = "the masses do not sum to 1",
        check_masses(
            |x, y| {
                let [_, m1, m2] = kernel::chart::mass_ratio::masses_at::<f64>(x, y);
                [1.0, m1, m2]
            },
            4.0 * f64::EPSILON
        )
    );

    fn check_quick(draft: &Draft, forbidden: bool) {
        let built = build(draft, false).expect("the draft builds");
        let a = quick_render(&built, [3, 3], 20.0, &|| true).expect("a horizon of 20 is accepted");
        let b = quick_render(&built, [3, 3], 20.0, &|| true).expect("a horizon of 20 is accepted");
        assert_eq!(a, b, "the same cells give the same outcomes");
        assert_eq!(a.len(), 9);
        let blank = a.iter().filter(|c| c.is_none()).count();
        assert_eq!(blank > 0, forbidden, "blank cells are the forbidden ones");
        // A job told to stop after two cells stops there, with no result: it asked once more than it ran.
        let asked = std::cell::Cell::new(0);
        let stopped = quick_render(&built, [3, 3], 20.0, &|| {
            asked.set(asked.get() + 1);
            asked.get() <= 2
        });
        assert!(stopped.is_err(), "the job ran on after it was stopped");
        assert_eq!(
            asked.get(),
            3,
            "the job asked once per cell until it stopped"
        );
    }

    #[test]
    fn quick_render_blanks_forbidden_cells() {
        check_quick(&latent_draft(0, 1), false);
        let beyond = Draft {
            axes: [
                Axis::Latent({
                    let mut q = [0.0; 8];
                    q[6] = 1.0;
                    q
                }),
                Axis::Physical {
                    quantity: "α".into(),
                    range: ALPHA,
                },
            ],
            // Linear: a warped axis keeps to where `α` exists, so only the linear option leaves it.
            composition: Composition {
                warps: [Warp::Feasibility, Warp::Linear],
                ..Composition::default()
            },
            z0: FROZEN,
        };
        check_quick(&beyond, true);
    }

    negative_control!(
        quick_render_blanks_forbidden_cells,
        "a latent draft is expected to blank cells",
        expected = "blank cells are the forbidden ones",
        check_quick(&latent_draft(0, 1), true)
    );
    /// A chart that projects the left quarter of the square onto its feasible region instead of rejecting it.
    fn projects_left_quarter(u: f64, v: f64) -> ValidationResult {
        if u < 0.25 {
            ValidationResult::Project {
                u: 0.25,
                v,
                failed: Constraint::AxisDomain,
            }
        } else {
            ValidationResult::Valid
        }
    }

    fn check_project(counter: Counter) {
        let got = counter(&projects_left_quarter);
        assert_eq!(got.total, SIDE * SIDE);
        assert_eq!(
            got.forbidden,
            SIDE * SIDE / 4,
            "a projected cell is outside the chart: 16 of 64 columns"
        );
    }

    #[test]
    fn a_projected_cell_is_forbidden() {
        check_project(every_failure);
    }

    negative_control!(
        a_projected_cell_is_forbidden,
        "a count of rejections alone does not see a projected cell",
        expected = "a projected cell is outside the chart",
        check_project(rejects_only)
    );

    fn burrau_draft(m: u32, n: u32) -> Draft {
        Draft {
            axes: [Axis::Burrau { m, n }, Axis::Burrau { m, n }],
            composition: Composition::default(),
            z0: FROZEN,
        }
    }

    /// The Euclid plane's default window on `(m, n)`: `u = ln m / ln 32` along the log axis, `v = (n/m − 1/32) / (15/16)`
    /// along the linear one, a half-width of [`BURRAU_VIEW_HALF`] on each axis.
    fn check_around(m: u32, n: u32, around: bool) {
        let window = build(&burrau_draft(m, n), around)
            .expect("the Burrau draft builds")
            .window();
        let want = [
            f64::from(m).ln() / 32f64.ln(),
            (f64::from(n) / f64::from(m) - 1.0 / 32.0) / (15.0 / 16.0),
        ];
        for (k, want) in want.into_iter().enumerate() {
            assert!(
                (window.centre[k] - want).abs() < 1e-12,
                "the window centres on (m, n): axis {k} at {}, want {}",
                window.centre[k],
                want
            );
            assert_eq!(window.half[k], BURRAU_VIEW_HALF.number(), "the half-width");
        }
    }

    #[test]
    fn the_burrau_window_centres_on_m_n() {
        check_around(3, 2, true);
        check_around(5, 2, true);
        let whole = build(&burrau_draft(3, 2), false).unwrap().window();
        assert_eq!(
            whole,
            Window::SQUARE,
            "without the neighbourhood, the square"
        );
    }

    negative_control!(
        the_burrau_window_centres_on_m_n,
        "the whole square is not the neighbourhood of (3, 2)",
        expected = "the window centres on (m, n)",
        check_around(3, 2, false)
    );

    #[test]
    fn a_nan_draft_is_the_same_draft() {
        let mut nan = latent_draft(0, 1);
        nan.z0[0] = f64::NAN;
        let copy = nan.clone();
        // `==` calls a draft with a NaN field new on every comparison; `same` does not.
        assert!(nan != copy);
        assert!(nan.same(&copy), "a NaN draft is the same draft as its copy");
        let mut other = copy.clone();
        other.z0[1] = 0.5;
        assert!(!nan.same(&other), "a different field is a different draft");
        assert!(!latent_draft(0, 1).same(&latent_draft(0, 2)));
        assert!(burrau_draft(3, 2).same(&burrau_draft(3, 2)));
        assert!(!burrau_draft(3, 2).same(&burrau_draft(5, 2)));
    }

    negative_control!(
        a_nan_draft_is_the_same_draft,
        "comparing by == calls a NaN draft changed",
        expected = "a NaN draft is the same draft as its copy",
        {
            let mut nan = latent_draft(0, 1);
            nan.z0[0] = f64::NAN;
            assert!(
                nan == nan.clone(),
                "a NaN draft is the same draft as its copy"
            );
        }
    );
}
