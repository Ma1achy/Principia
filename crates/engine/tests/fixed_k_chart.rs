//! The fixed-`k` chart (design `principia_chart_composition.md` § 3.2, "Fixed `k`"): `(ξ, η)` over `D₁₁ ∪ D₁₂`, each
//! pixel started on the rigid rotation `v = ωJr`, `ω² = 2k|U|/I`, and the registry's axis `k`. Criteria, written before
//! the first run; `eps` is `f64::EPSILON`, every quantity read in this file from the decode's state and not from the
//! chart's own helpers.
//!
//! - `fixed_k_chart_virial`: at every valid pixel of an 11 × 11 grid of the window, at `k ∈ {0, 0.1, 0.35, 0.7}`, equal
//!   masses and `(0.5, 0.3, 0.2)`, the state's `T/|U|` is `k` within `64·eps·k`, and exactly 0 at `k = 0` (`T = 0`);
//!   at least 60 valid pixels per mass set. Control: `ω² = k|U|/I` (a lost factor 2), off by a factor 1/2.
//! - `fixed_k_chart_rigid`: at the same pixels, `pᵢ = mᵢ·ω·J rᵢ` with `ω = L_z/I`, each component within
//!   `64·eps·mᵢ·|ω|·|rᵢ|` (floored at `64·eps·10⁻³` for the near-zero ones); `Σp = 0` within `64·eps·Σ|p|`; the
//!   centre of mass within `64·eps`; `I = 1` within `64·eps`. Control: one body's momentum sheared by `10⁻⁶·|p|`.
//! - `fixed_k_chart_sense`: counter-clockwise has `L_z > 0` at every pixel of `k > 0`, clockwise `L_z < 0`, and the
//!   clockwise state is the counter-clockwise one with every momentum negated exactly (positions bitwise equal,
//!   `pᶜʷ + pᶜᶜʷ = 0`): time reversal, not a mirror. Control: the mirror `(ξ, −η)` read in its place, whose momenta
//!   are not the negatives.
//! - `fixed_k_chart_domain`: over a 300 × 200 grid of cell centres of the window, the chart accepts exactly the cells the
//!   printed inequalities `ξ ≥ 0`, `η ≥ 0`, `(ξ − ½)² + η² ≤ 1` accept, and the accepted fraction is the area of
//!   `D₁₁ ∪ D₁₂` over the window's, `(π/3 + √3/8)/1.5`, within 0.005. Control: the mirrored disc `(ξ + ½)²`.
//! - `fixed_k_chart_lagrange`: at the equilateral pixel, equal masses, `k = ½`, the decode is the Lagrange circular
//!   start (`engine::trajectory::Lagrange`, an outside, analytic fixture) at `I = 1`: positions within `64·eps`, momenta
//!   within `256·eps`; clockwise is its negation. Control: `k = 0.45`.
//! - `fixed_k_chart_row`: the registry's `k` has a closed inverse that is the chart's construction: `forward(inverse(x))
//!   = x` within `64·eps·max(1, x)` on 12 decodes at `x ∈ {0, 0.2, 0.5, 0.9}`; the masses and positions are bitwise
//!   held; the state is the chart's own state at that pixel and `k` (momenta within `64·eps·max|p|`); `L_z ≥ 0`. An
//!   axis `k` is refused under hold `E` and under hold `L_z` (`AxisAndHold`) and beside `Q` (`SameQuantity`).
//!   Control: the clockwise inverse in its place.

use engine::chart_authoring::fixed_k::FixedKPreset;
use engine::chart_authoring::registry::{AxisSpec, ChartSpec, Registry};
use engine::chart_authoring::validate::{validate_spec, Refusal};
use engine::chart_authoring::Authored;
use engine::trajectory::{Lagrange, Member};
use kernel::chart::fixed_k::{decode_at, in_domain};
use kernel::chart::{Chart, FixedK, ValidationResult};
use kernel::decode::mass::from_masses;
use kernel::decode::Ic;
use kernel::generated::links::Defaults;
use validation::negative_control;

const EPS: f64 = f64::EPSILON;
const EQUAL: [f64; 3] = [1.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0];
const UNEQUAL: [f64; 3] = [0.5, 0.3, 0.2];
const KS: [f64; 4] = [0.0, 0.1, 0.35, 0.7];

#[derive(Clone, Copy, PartialEq)]
#[cfg_attr(not(feature = "controls"), allow(dead_code))]
enum Fault {
    None,
    HalfOmega,
    Sheared,
    Mirror,
    WrongSense,
    MirroredDisc,
    WrongK,
}

fn chart(m: [f64; 3], k: f64, clockwise: bool) -> FixedK<f64> {
    FixedKPreset { m, k, clockwise }.chart()
}

/// The valid pixels `(u, v)` of an 11 × 11 grid of `c`'s window.
fn pixels(c: &FixedK<f64>) -> Vec<(f64, f64)> {
    (0..11)
        .flat_map(|i| (0..11).map(move |j| (i as f64 / 10.0, j as f64 / 10.0)))
        .filter(|&(u, v)| c.validate(u, v) == ValidationResult::Valid)
        .collect()
}

fn dot(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn len(a: [f64; 2]) -> f64 {
    dot(a, a).sqrt()
}
fn kinetic(ic: &Ic<f64>) -> f64 {
    (0..3)
        .map(|i| dot(ic.p[i], ic.p[i]) / (2.0 * ic.m[i]))
        .sum()
}
fn potential(ic: &Ic<f64>) -> f64 {
    let d = |i: usize, j: usize| len([ic.r[i][0] - ic.r[j][0], ic.r[i][1] - ic.r[j][1]]);
    -(ic.m[0] * ic.m[1] / d(0, 1) + ic.m[0] * ic.m[2] / d(0, 2) + ic.m[1] * ic.m[2] / d(1, 2))
}
fn inertia(ic: &Ic<f64>) -> f64 {
    (0..3).map(|i| ic.m[i] * dot(ic.r[i], ic.r[i])).sum()
}
fn lz(ic: &Ic<f64>) -> f64 {
    (0..3)
        .map(|i| ic.r[i][0] * ic.p[i][1] - ic.r[i][1] * ic.p[i][0])
        .sum()
}

/// The state at `(u, v)`, the control's fault applied to the construction.
fn state(c: &FixedK<f64>, u: f64, v: f64, fault: Fault) -> Ic<f64> {
    let mut ic = c.decode::<Defaults, f64>(u, v).ic;
    match fault {
        Fault::HalfOmega => {
            for p in &mut ic.p {
                *p = [p[0] / 2f64.sqrt(), p[1] / 2f64.sqrt()];
            }
        }
        Fault::Sheared => {
            let s = 1e-6 * len(ic.p[0]);
            ic.p[0][0] += s * ic.r[0][0] / len(ic.r[0]);
            ic.p[0][1] += s * ic.r[0][1] / len(ic.r[0]);
        }
        _ => {}
    }
    ic
}

fn check_virial(fault: Fault) {
    let mut worst = 0.0f64;
    for m in [EQUAL, UNEQUAL] {
        let mut n = 0;
        for k in KS {
            let c = chart(m, k, false);
            for (u, v) in pixels(&c) {
                let ic = state(&c, u, v, fault);
                let read = kinetic(&ic) / -potential(&ic);
                if k == 0.0 {
                    assert!(kinetic(&ic) == 0.0, "T ≠ 0 at k = 0: {}", kinetic(&ic));
                } else {
                    worst = worst.max((read - k).abs() / (EPS * k));
                    assert!(
                        (read - k).abs() <= 64.0 * EPS * k,
                        "T/|U| = {read} is not k = {k} at ({u}, {v}), masses {m:?}"
                    );
                }
                n += 1;
            }
        }
        assert!(n >= 4 * 60, "{n} valid pixels");
    }
    println!("fixed_k_chart_virial: worst |T/|U| − k| = {worst:.2} eps·k (limit 64)");
}

#[test]
fn fixed_k_chart_virial() {
    check_virial(Fault::None);
}
negative_control!(
    fixed_k_chart_virial,
    "ω² = k|U|/I, a lost factor 2",
    expected = "is not k",
    check_virial(Fault::HalfOmega)
);

fn check_rigid(fault: Fault) {
    for m in [EQUAL, UNEQUAL] {
        for k in KS {
            let c = chart(m, k, false);
            for (u, v) in pixels(&c) {
                let ic = state(&c, u, v, fault);
                let i = inertia(&ic);
                assert!((i - 1.0).abs() <= 64.0 * EPS, "I = {i}");
                let w = lz(&ic) / i;
                for j in 0..3 {
                    let jr = [-ic.r[j][1], ic.r[j][0]];
                    let scale = (ic.m[j] * w.abs() * len(ic.r[j])).max(1e-3);
                    for (a, jra) in jr.iter().enumerate() {
                        let want = ic.m[j] * w * jra;
                        assert!(
                            (ic.p[j][a] - want).abs() <= 64.0 * EPS * scale,
                            "not rigid: p[{j}][{a}] = {} against {want}",
                            ic.p[j][a]
                        );
                    }
                }
                let abs: f64 = ic.p.iter().map(|p| len(*p)).sum();
                for a in 0..2 {
                    let total: f64 = (0..3).map(|j| ic.p[j][a]).sum();
                    assert!(total.abs() <= 64.0 * EPS * abs.max(1e-3), "Σp = {total}");
                    let com: f64 = (0..3).map(|j| ic.m[j] * ic.r[j][a]).sum();
                    assert!(com.abs() <= 64.0 * EPS, "the centre of mass is at {com}");
                }
            }
        }
    }
}

#[test]
fn fixed_k_chart_rigid() {
    check_rigid(Fault::None);
}
negative_control!(
    fixed_k_chart_rigid,
    "one body's momentum sheared",
    expected = "not rigid",
    check_rigid(Fault::Sheared)
);

fn check_sense(fault: Fault) {
    for m in [EQUAL, UNEQUAL] {
        for k in KS.iter().copied().filter(|&k| k > 0.0) {
            let (ccw, cw) = (chart(m, k, false), chart(m, k, true));
            for (u, v) in pixels(&ccw) {
                let a = state(&ccw, u, v, Fault::None);
                assert!(lz(&a) > 0.0, "counter-clockwise has L_z = {}", lz(&a));
                // The mirror reads the pixel (ξ, −η): the window's `v` flipped about the centre line.
                let b = if fault == Fault::Mirror {
                    let mirrored = FixedK {
                        centre: [ccw.centre[0], -ccw.centre[1]],
                        ..cw
                    };
                    state(&mirrored, u, 1.0 - v, Fault::None)
                } else {
                    state(&cw, u, v, Fault::None)
                };
                assert!(lz(&b) < 0.0, "clockwise has L_z = {}", lz(&b));
                for j in 0..3 {
                    assert!(
                        a.r[j][0].to_bits() == b.r[j][0].to_bits()
                            && a.r[j][1].to_bits() == b.r[j][1].to_bits(),
                        "the sense moved a position"
                    );
                    for d in 0..2 {
                        assert!(
                            a.p[j][d] + b.p[j][d] == 0.0,
                            "the clockwise momentum is not the negative: {} and {}",
                            a.p[j][d],
                            b.p[j][d]
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn fixed_k_chart_sense() {
    check_sense(Fault::None);
}
negative_control!(
    fixed_k_chart_sense,
    "the mirror in place of the other sense",
    expected = "moved a position",
    check_sense(Fault::Mirror)
);

/// The printed inequalities of the module's note, with the mirrored disc for the control.
fn printed(xi: f64, eta: f64, fault: Fault) -> bool {
    let disc = if fault == Fault::MirroredDisc {
        (xi + 0.5).powi(2) + eta * eta
    } else {
        (xi - 0.5).powi(2) + eta * eta
    };
    xi >= 0.0 && eta >= 0.0 && disc <= 1.0
}

fn check_domain(fault: Fault) {
    let c = chart(EQUAL, 0.35, false);
    let (nu, nv) = (300usize, 200usize);
    let mut accepted = 0usize;
    for i in 0..nu {
        for j in 0..nv {
            let (u, v) = ((i as f64 + 0.5) / nu as f64, (j as f64 + 0.5) / nv as f64);
            let [xi, eta] = c.point::<f64>(u, v);
            let ok = c.validate(u, v) == ValidationResult::Valid;
            assert!(
                ok == printed(xi, eta, fault),
                "the chart and the printed inequalities disagree at ({xi}, {eta})"
            );
            assert_eq!(ok, in_domain(xi, eta));
            accepted += usize::from(ok);
        }
    }
    let fraction = accepted as f64 / (nu * nv) as f64;
    let want = (std::f64::consts::PI / 3.0 + 3f64.sqrt() / 8.0) / 1.5;
    println!("fixed_k_chart_domain: accepted {fraction:.5} against {want:.5} (limit 0.005)");
    assert!(
        (fraction - want).abs() <= 0.005,
        "the accepted fraction {fraction} is not the domain's {want}"
    );
}

#[test]
fn fixed_k_chart_domain() {
    check_domain(Fault::None);
}
negative_control!(
    fixed_k_chart_domain,
    "the mirrored disc",
    expected = "disagree",
    check_domain(Fault::MirroredDisc)
);

fn check_lagrange(fault: Fault) {
    let lagrange = Lagrange::new(EQUAL, Member::Circular, 64.0).start();
    let k = if fault == Fault::WrongK { 0.45 } else { 0.5 };
    let (mut wr, mut wp) = (0.0f64, 0.0f64);
    let eta = 3f64.sqrt() / 2.0;
    for clockwise in [false, true] {
        let d = decode_at(&from_masses(EQUAL), 0.0, eta, k, clockwise).ic;
        let sign = if clockwise { -1.0 } else { 1.0 };
        for j in 0..3 {
            for a in 0..2 {
                wr = wr.max((d.r[j][a] - lagrange.r[j][a]).abs() / EPS);
                wp = wp.max((d.p[j][a] - sign * lagrange.p[j][a]).abs() / EPS);
                assert!(
                    (d.r[j][a] - lagrange.r[j][a]).abs() <= 64.0 * EPS,
                    "Lagrange: position [{j}][{a}] is {} against {}",
                    d.r[j][a],
                    lagrange.r[j][a]
                );
                assert!(
                    (d.p[j][a] - sign * lagrange.p[j][a]).abs() <= 256.0 * EPS,
                    "Lagrange: momentum [{j}][{a}] is {} against {}",
                    d.p[j][a],
                    sign * lagrange.p[j][a]
                );
            }
        }
        println!(
            "fixed_k_chart_lagrange: worst position {wr:.1} eps (64), momentum {wp:.1} eps (256)"
        );
    }
}

#[test]
fn fixed_k_chart_lagrange() {
    check_lagrange(Fault::None);
}
negative_control!(
    fixed_k_chart_lagrange,
    "k = 0.45 at the equilateral pixel",
    expected = "Lagrange: momentum",
    check_lagrange(Fault::WrongK)
);

fn check_row(fault: Fault) {
    let registry = Registry::standard();
    let row = registry.row("k").expect("the registry has a k row");
    let (forward, invert) = (row.forward.unwrap(), row.invert.unwrap());
    let mut checked = 0;
    for m in [EQUAL, UNEQUAL] {
        let rest = chart(m, 0.0, false);
        for (n, (u, v)) in pixels(&rest).into_iter().step_by(7).take(6).enumerate() {
            let at_rest = rest.decode::<Defaults, f64>(u, v).ic;
            for x in [0.0, 0.2, 0.5, 0.9] {
                let mut ic = invert(&at_rest, x).expect("the inverse exists for k ≥ 0");
                if fault == Fault::WrongSense {
                    for p in &mut ic.p {
                        *p = [-p[0], -p[1]];
                    }
                }
                let read = forward(&ic);
                assert!(
                    (read - x).abs() <= 64.0 * EPS * x.max(1.0),
                    "k reads {read} for {x}"
                );
                for j in 0..3 {
                    assert!(
                        ic.m[j].to_bits() == at_rest.m[j].to_bits()
                            && (0..2).all(|a| ic.r[j][a].to_bits() == at_rest.r[j][a].to_bits()),
                        "the inverse moved the masses or positions"
                    );
                }
                assert!(lz(&ic) >= 0.0, "the row's sense is not counter-clockwise");
                let own = chart(m, x, false).decode::<Defaults, f64>(u, v).ic;
                let big = own.p.iter().map(|p| len(*p)).fold(0.0, f64::max);
                for j in 0..3 {
                    for a in 0..2 {
                        assert!(
                            (ic.p[j][a] - own.p[j][a]).abs() <= 64.0 * EPS * big.max(1e-3),
                            "the row's state is not the chart's"
                        );
                    }
                }
                checked += 1;
            }
            let _ = n;
        }
    }
    assert!(checked >= 12 * 4 / 2, "{checked} states checked");
    let spec = |h: &str, v: &str| ChartSpec::new(AxisSpec::pick(h), AxisSpec::pick(v), [0.0; 8]);
    assert!(validate_spec(&registry, &spec("k", "α")).is_ok());
    let mut held_e = spec("k", "α");
    held_e.constraints.hold_e = Some(-0.5);
    let mut held_lz = spec("k", "α");
    held_lz.constraints.hold_lz = Some(0.3);
    for held in [held_e, held_lz] {
        assert!(
            matches!(
                validate_spec(&registry, &held),
                Err(Refusal::AxisAndHold { .. })
            ),
            "k under a hold is not refused"
        );
    }
    assert!(matches!(
        validate_spec(&registry, &spec("k", "Q")),
        Err(Refusal::SameQuantity { .. })
    ));
}

#[test]
fn fixed_k_chart_row() {
    check_row(Fault::None);
}
negative_control!(
    fixed_k_chart_row,
    "the clockwise inverse",
    expected = "counter-clockwise",
    check_row(Fault::WrongSense)
);

#[test]
fn fixed_k_chart_descriptor() {
    let d = chart(EQUAL, 0.35, false).descriptor();
    assert_eq!(d.axes[0].name(), "ξ");
    assert_eq!(d.axes[1].name(), "η");
    assert!(
        d.conventions
            .iter()
            .any(|c| c.statement.contains("rigid rotation")),
        "the descriptor does not name the construction"
    );
}
negative_control!(
    fixed_k_chart_descriptor,
    "a descriptor without the construction",
    expected = "does not name the construction",
    {
        let mut d = chart(EQUAL, 0.35, false).descriptor();
        d.conventions.clear();
        assert!(
            d.conventions
                .iter()
                .any(|c| c.statement.contains("rigid rotation")),
            "the descriptor does not name the construction"
        );
    }
);

mod isosceles {
    //! The isosceles preset and its rows (`engine::chart_authoring::isosceles`, the `Q₁` and `P₁` rows), and whether the
    //! march passes the section's head-on meetings. Criteria:
    //!
    //! - `isosceles_preset`: the window is the half-disc's box, `(Q₁, P₁) = (0, −1)`, `(1, −1)`, `(0, 1)`, `(1, 1)`, `(½, 0)` at
    //!   the corners and the centre within 1e-15; the masses are equal and sum to 1 within 4ε; the run is Aarseth–Zare ×
    //!   RK4 at `r_coll = 0`, f64 only; the chart's descriptor names `Q₁`, `P₁` and the mirror, and `validate` accepts the
    //!   chart. Control: a window centred at `P₁ = ½`.
    //! - `isosceles_descriptor`: the descriptor names its axes and the mirror. Control: its conventions cleared.
    //! - `isosceles_rows`: at every grid point of the open half-disc the registry's `Q₁` and `P₁` forwards read the chart's
    //!   decode back to `(Q₁, P₁)` within 1e-12, and the pair is accepted bare and refused under hold `E`, which fixes `Q₁`;
    //!   on 12 latent decodes, each scaled to `T/|U| = 1/4`, the two inverses commute, `Q₁` then `P₁` against `P₁` then `Q₁`: each momentum within
    //!   `64ε·max|p|`, and each target read back within `64ε·max(1, |x|)`, wherever both orders exist. Control: `Q₁`'s target
    //!   handed to `P₁`'s inverse.
    //! - `isosceles_march`: over the 14 points `Q₁ ∈ {0.2, 0.4, 0.6, 0.8}`, `P₁ ∈ {−0.6, −0.2, 0.2, 0.6}` with
    //!   `Q₁² + P₁² ≤ 0.8`, decoded at f64 under Aarseth–Zare × RK4 (the preset's run): under the default `r_coll` every
    //!   start ends `collision` by `t = 50` (why the preset sets 0; by `t = 50`, since a pair flying apart near `E = 0` first
    //!   meets after `t = 20`); at `r_coll = 0`, marched to `t = 20`, at least half end `bounded` or `escape`; and every start that ends `bounded` keeps the mirror, `|ρ·λ|/(|ρ||λ|) ≤ 1e-6`, and its energy, `|ΔE/E| ≤
    //!   1e-5`, with at least one such start checked. The mirror bound: an exact mirror is broken only by rounding, `1e-16`
    //!   per step grown by the flow's divergence over 20 time units; `1e-6` leaves ten decades. Control: every start with
    //!   body 2 given a momentum `0.05·|p_λ|` along the pair's line, off the mirror.

    use engine::chart_authoring::descriptor::Authored;
    use engine::chart_authoring::isosceles::IsoscelesPreset;
    use engine::chart_authoring::registry::{AxisSpec, ChartSpec, Registry};
    use engine::chart_authoring::validate::{validate as validate_chart, validate_spec, Refusal};
    use engine::contract::sim_config::{Regularisation, Stepper};
    use engine::contract::sim_uniforms::{dt_macro_for, SimUniforms};
    use engine::dispatch::validate::validate;
    use kernel::chart::Chart;
    use kernel::decode::{decode, Ic, Latent as Controls};
    use kernel::detect::escape_rule::DefaultRule;
    use kernel::driver::march::march_rule;
    use kernel::generated::links::Defaults;
    use kernel::occupant::rk4::Rk4;
    use kernel::payload::{sd_state, STATE_BOUNDED, STATE_COLLISION, STATE_ESCAPE};
    use kernel::regularisation::az::AarsethZare;
    use kernel::regularisation::Composed;
    use kernel::stage::survey::FieldAz;
    use validation::negative_control;

    /// The open half-disc's grid points.
    fn grid() -> Vec<[f64; 2]> {
        let mut out = Vec::new();
        for i in 1..10 {
            for j in -9..10 {
                let (q1, p1) = (f64::from(i) / 10.0, f64::from(j) / 10.0);
                if q1 * q1 + p1 * p1 < 1.0 {
                    out.push([q1, p1]);
                }
            }
        }
        out
    }

    /// The window coordinates `(u, v)` of `(Q₁, P₁)` on the preset's chart.
    fn uv(q1: f64, p1: f64) -> (f64, f64) {
        (q1, (p1 + 1.0) / 2.0)
    }

    fn check_preset(centre_p: f64) {
        let p = IsoscelesPreset::equal();
        let mut c = p.chart();
        c.centre[1] = centre_p;
        for (u, v, want) in [
            (0.0, 0.0, [0.0, -1.0]),
            (1.0, 0.0, [1.0, -1.0]),
            (0.0, 1.0, [0.0, 1.0]),
            (1.0, 1.0, [1.0, 1.0]),
            (0.5, 0.5, [0.5, 0.0]),
        ] {
            let got: [f64; 2] = c.point(u, v);
            assert!(
                (got[0] - want[0]).abs() <= 1e-15 && (got[1] - want[1]).abs() <= 1e-15,
                "the window's ({u}, {v}) is {got:?}, not the half-disc box's {want:?}"
            );
        }
        assert!(
            (p.m.iter().sum::<f64>() - 1.0).abs() <= 4.0 * f64::EPSILON
                && p.m[0] == p.m[1]
                && p.m[1] == p.m[2]
        );
        let run = p.run();
        assert_eq!(run.integrator.regularisation, Regularisation::AarsethZare);
        assert_eq!(run.integrator.stepper, Stepper::Rk4);
        assert!(run.r_coll == 0.0 && run.f64_only);
        check_descriptor(&p.chart().descriptor());
        if let Err(e) = validate_chart(p.chart(), None) {
            panic!("the preset's chart is refused: {e:?}");
        }
    }

    fn check_descriptor(d: &engine::chart_authoring::descriptor::ChartDescriptor) {
        assert_eq!(d.axes[0].name(), "Q₁");
        assert_eq!(d.axes[1].name(), "P₁");
        assert!(
            d.conventions.iter().any(|c| c.statement.contains("mirror")),
            "the descriptor does not name the mirror"
        );
    }

    #[test]
    fn isosceles_preset() {
        check_preset(0.0);
    }

    #[test]
    fn isosceles_descriptor() {
        check_descriptor(&IsoscelesPreset::equal().chart().descriptor());
    }

    negative_control!(
        isosceles_descriptor,
        "a descriptor without the mirror",
        expected = "does not name the mirror",
        {
            let mut d = IsoscelesPreset::equal().chart().descriptor();
            d.conventions.clear();
            check_descriptor(&d)
        }
    );

    negative_control!(
        isosceles_preset,
        "a window centred at P₁ = ½",
        expected = "not the half-disc box's",
        check_preset(0.5)
    );

    /// `ic` with its momenta scaled to `T/|U| = 1/4`.
    fn quarter(ic: &Ic<f64>) -> Ic<f64> {
        let (t, u) = (
            energy(ic.m, ic.r, ic.p) - energy(ic.m, ic.r, [[0.0; 2]; 3]),
            -energy(ic.m, ic.r, [[0.0; 2]; 3]),
        );
        let c = (0.25 * u / t).sqrt();
        let mut out = *ic;
        out.p = ic.p.map(|p| [c * p[0], c * p[1]]);
        out
    }

    fn check_rows(transposed: bool) {
        let registry = Registry::standard();
        let (q, p) = (
            registry.row("Q₁").expect("the Q₁ row"),
            registry.row("P₁").expect("the P₁ row"),
        );
        let (fq, iq, fp, ip) = (
            q.forward.unwrap(),
            q.invert.unwrap(),
            p.forward.unwrap(),
            p.invert.unwrap(),
        );
        let chart = IsoscelesPreset::equal().chart();
        for [q1, p1] in grid() {
            let (u, v) = uv(q1, p1);
            let ic = chart.decode::<Defaults, f64>(u, v).ic;
            let got = [fq(&ic), fp(&ic)];
            assert!(
                (got[0] - q1).abs() <= 1e-12 && (got[1] - p1).abs() <= 1e-12,
                "({q1}, {p1}) reads back as {got:?}"
            );
        }
        let pick =
            |h: &str, v: &str| ChartSpec::new(AxisSpec::pick(h), AxisSpec::pick(v), [0.0; 8]);
        assert!(validate_spec(&registry, &pick("Q₁", "P₁")).is_ok());
        let mut held_e = pick("Q₁", "P₁");
        held_e.constraints.hold_e = Some(-0.5);
        assert!(
            matches!(
                validate_spec(&registry, &held_e),
                Err(Refusal::AxisAndHold { .. })
            ),
            "Q₁ under hold E is not refused"
        );
        let mut s = 37u64;
        let mut next = || {
            s = s
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            ((s >> 11) as f64 / (1u64 << 53) as f64) * 2.4 - 1.2
        };
        let mut checked = 0;
        for _ in 0..12 {
            let z: [f64; 8] = std::array::from_fn(|_| next());
            // Read where the system is bound, the momenta scaled to `T/|U| = 1/4`, so `P₁² ≤ 1/4` and both targets have a
            // state.
            let ic = decode::<Defaults, f64>(&Controls::new(z)).ic;
            let ic = quarter(&ic);
            let (x, y) = (0.45, 0.3);
            let (a, b) = if transposed { (y, x) } else { (x, y) };
            let one = iq(&ic, a).and_then(|t| ip(&t, b));
            let two = ip(&ic, b).and_then(|t| iq(&t, a));
            let (Some(one), Some(two)) = (one, two) else {
                continue;
            };
            let big = one.p.iter().flatten().fold(0.0f64, |m, p| m.max(p.abs()));
            for j in 0..3 {
                for k in 0..2 {
                    assert!(
                        (one.p[j][k] - two.p[j][k]).abs() <= 64.0 * f64::EPSILON * big,
                        "the two inverses do not commute"
                    );
                }
            }
            assert!(
                (fq(&one) - x).abs() <= 64.0 * f64::EPSILON,
                "Q₁ is not read back"
            );
            assert!(
                (fp(&one) - y).abs() <= 64.0 * f64::EPSILON,
                "P₁ is not read back"
            );
            checked += 1;
        }
        assert!(checked >= 6, "{checked} decodes checked");
    }

    #[test]
    fn isosceles_rows() {
        check_rows(false);
    }

    negative_control!(
        isosceles_rows,
        "Q₁'s target handed to P₁'s inverse",
        expected = "read back",
        check_rows(true)
    );

    fn energy(m: [f64; 3], r: [[f64; 2]; 3], p: [[f64; 2]; 3]) -> f64 {
        let k: f64 = (0..3)
            .map(|i| (p[i][0] * p[i][0] + p[i][1] * p[i][1]) / (2.0 * m[i]))
            .sum();
        let d = |a: usize, b: usize| (r[a][0] - r[b][0]).hypot(r[a][1] - r[b][1]);
        k - m[0] * m[1] / d(0, 1) - m[0] * m[2] / d(0, 2) - m[1] * m[2] / d(1, 2)
    }

    /// `|ρ·λ|/(|ρ||λ|)`: 0 on the mirror.
    fn off_mirror(m: [f64; 3], r: [[f64; 2]; 3]) -> f64 {
        let rho = [r[1][0] - r[0][0], r[1][1] - r[0][1]];
        let w = m[0] + m[1];
        let g = [
            (m[0] * r[0][0] + m[1] * r[1][0]) / w,
            (m[0] * r[0][1] + m[1] * r[1][1]) / w,
        ];
        let lam = [r[2][0] - g[0], r[2][1] - g[1]];
        (rho[0] * lam[0] + rho[1] * lam[1]).abs() / (rho[0].hypot(rho[1]) * lam[0].hypot(lam[1]))
    }

    /// The state Aarseth–Zare × RK4 ends `ic` in at f64 by `horizon` under `r_coll`, with its final positions and momenta.
    fn march(ic: &Ic<f64>, r_coll: f64, horizon: f64) -> (u32, [[f64; 2]; 3], [[f64; 2]; 3]) {
        let v = validate(&SimUniforms {
            t_horizon: horizon,
            dt_macro: dt_macro_for(horizon),
            r_coll,
            ..SimUniforms::default()
        })
        .expect("the key is accepted");
        let out = march_rule::<Composed<Rk4, AarsethZare<FieldAz>>, f64, DefaultRule<f64>>(
            ic,
            &validation::drift::grid::<Composed<Rk4, AarsethZare<FieldAz>>, _>(
                &v.wrapper_uniforms_f64(),
            ),
            v.collision_radius(),
            false,
            u32::MAX,
        );
        (sd_state(out.packed_a), out.r, out.p)
    }

    fn check_march(kick: f64) {
        let chart = IsoscelesPreset::equal().chart();
        let mut starts = Vec::new();
        for q1 in [0.2, 0.4, 0.6, 0.8] {
            for p1 in [-0.6, -0.2, 0.2, 0.6] {
                if q1 * q1 + p1 * p1 <= 0.8 {
                    let (u, v) = uv(q1, p1);
                    let mut ic = chart.decode::<Defaults, f64>(u, v).ic;
                    // Body 2's momentum along the pair's line, balanced by the pair, so Σp stays 0.
                    let rho = [ic.r[1][0] - ic.r[0][0], ic.r[1][1] - ic.r[0][1]];
                    let n = rho[0].hypot(rho[1]);
                    let d = kick * ic.p[2][0].hypot(ic.p[2][1]);
                    for (i, c) in [(2, 1.0), (0, -0.5), (1, -0.5)] {
                        ic.p[i][0] += c * d * rho[0] / n;
                        ic.p[i][1] += c * d * rho[1] / n;
                    }
                    starts.push(((q1, p1), ic));
                }
            }
        }
        assert_eq!(starts.len(), 14);
        let (mut decided, mut checked, mut missed) = (0, 0, Vec::new());
        let (mut worst_mirror, mut worst_e) = (0.0f64, 0.0f64);
        for ((q1, p1), ic) in &starts {
            if march(ic, 1e-3, 50.0).0 != STATE_COLLISION {
                missed.push((*q1, *p1));
            }
            let (state, r, p) = march(ic, 0.0, 20.0);
            if matches!(state, STATE_BOUNDED | STATE_ESCAPE) {
                decided += 1;
            }
            if state == STATE_BOUNDED {
                checked += 1;
                let e0 = energy(ic.m, ic.r, ic.p);
                // `f64::max` drops a NaN, so a non-finite reading counts as the worst.
                let worst = |x: f64| if x.is_finite() { x } else { f64::INFINITY };
                worst_mirror = worst_mirror.max(worst(off_mirror(ic.m, r)));
                worst_e = worst_e.max(worst(((energy(ic.m, r, p) - e0) / e0).abs()));
            }
        }
        println!(
            "isosceles_march: {decided} of 14 decided, {checked} bounded; worst off-mirror {worst_mirror:e}, worst |ΔE/E| \
             {worst_e:e}"
        );
        assert!(2 * decided >= starts.len(), "only {decided} of 14 decided");
        assert!(checked >= 1, "no bounded start to check");
        assert!(
            worst_mirror <= 1e-6,
            "the mirror is not kept: {worst_mirror:e}"
        );
        assert!(worst_e <= 1e-5, "the energy is not kept: {worst_e:e}");
        assert!(
            missed.is_empty(),
            "{missed:?} do not end in a collision by t = 50 under the default r_coll"
        );
    }

    #[test]
    fn isosceles_march() {
        check_march(0.0);
    }

    negative_control!(
        isosceles_march,
        "body 2 given a momentum along the pair's line",
        expected = "the mirror is not kept",
        check_march(0.05)
    );
}
