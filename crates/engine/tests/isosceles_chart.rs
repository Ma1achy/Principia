//! The isosceles preset and its rows (`engine::chart_authoring::isosceles`, the `Q₁` and `P₁` rows), and whether the
//! march passes the section's head-on meetings. Criteria, written before the runs:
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
use kernel::driver::wrapper::integrate_detecting_rule;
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
    let pick = |h: &str, v: &str| ChartSpec::new(AxisSpec::pick(h), AxisSpec::pick(v), [0.0; 8]);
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
    let out = integrate_detecting_rule::<Composed<Rk4, AarsethZare<FieldAz>>, f64, DefaultRule<f64>>(
        ic,
        &v.wrapper_uniforms_f64(),
        v.collision_radius(),
        false,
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
            worst_mirror = worst_mirror.max(off_mirror(ic.m, r));
            worst_e = worst_e.max(((energy(ic.m, r, p) - e0) / e0).abs());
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
