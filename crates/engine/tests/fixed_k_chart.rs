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
