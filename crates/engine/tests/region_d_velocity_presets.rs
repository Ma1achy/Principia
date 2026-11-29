//! Region D's two velocity presets (composition design § 8.5, § 8.6). Criteria, written before the first run:
//!
//! - Rest: the preset's `q̄` is `+0` in all four floats (bits 0) and the decode's `q` is bits 0 at every pixel of a 9×9 grid.
//! - Eq. 3, units: reading `q̄` back into the papers' units gives eq. 3's printed `(5e-5, 5e-5, −1e-4)` within 8 ε
//!   relative, `ẏ = 0` exactly. Control: eq. 3 applied after canonicalising (the printed numbers taken as `q̄`'s
//!   canonical-unit momentum) reads back at least 10⁶ off.
//! - Eq. 3, spread: after `C` the speed of body 2 at D's corners has ratio `√(ℓ_max/ℓ_min)` within 8 ε, and at equal
//!   masses that is 1.19 to two places. Control: the same read on the after-canonicalising variant is 1.
//! - Statement: the eq. 3 statement contains "19%". Control: the statement dropped.

use engine::chart_authoring::region_d::{eq3_velocities, RegionD, Velocities};
use kernel::chart::Chart;
use kernel::generated::links::Defaults;
use validation::negative_control;

const EPS: f64 = f64::EPSILON;

#[derive(Clone, Copy, PartialEq)]
#[cfg_attr(not(feature = "controls"), allow(dead_code))]
enum Fault {
    None,
    AfterCanonical,
    NoStatement,
    NegativeZero,
}

fn corners() -> [(f64, f64); 3] {
    [(0.0, 0.0), (0.5, 0.0), (0.0, 3f64.sqrt() / 2.0)]
}

/// The preset's `q̄`, or with `AfterCanonical`, eq. 3's printed velocities used directly as canonical `p_λ`.
fn q_of(p: &RegionD, f: Fault) -> [f64; 4] {
    match f {
        Fault::AfterCanonical => [0.0, 0.0, eq3_velocities()[2][0], 0.0],
        _ => p.q_bar(),
    }
}

fn check_rest(fault: Fault) {
    let p = RegionD::equal(Velocities::Rest);
    let mut c = p.chart();
    if fault == Fault::NegativeZero {
        c.q[0] = -0.0;
    }
    assert!(c.q.iter().all(|x| x.to_bits() == 0), "q̄ is not +0");
    for i in 0..9 {
        for j in 0..9 {
            let d = c.decode::<Defaults, f64>(i as f64 / 8.0, j as f64 / 8.0);
            assert!(
                d.momentum.q.iter().all(|x| x.to_bits() == 0),
                "q ≠ +0 at ({i}, {j})"
            );
        }
    }
}

#[test]
fn region_d_velocity_presets_rest() {
    check_rest(Fault::None);
}
negative_control!(
    region_d_velocity_presets_rest,
    "a rest preset whose q has a −0",
    expected = "is not +0",
    check_rest(Fault::NegativeZero)
);

fn check_eq3(f: Fault) {
    let p = RegionD::equal(Velocities::Eq3);
    let q = q_of(&p, f);
    let v = p.velocities_from_q(q);
    let mut worst = 0.0f64;
    for (got, want) in v.iter().zip(eq3_velocities()) {
        worst = worst.max((got[0] - want[0]).abs() / (EPS * want[0].abs()));
        assert_eq!(got[1], 0.0, "ẏ ≠ 0");
    }
    println!("region_d_velocity_presets: units arm worst {worst:.2} ε");
    assert!(
        worst <= 8.0,
        "eq. 3's velocities in the papers' units are off by {worst} ε"
    );

    let mut c = p.chart();
    c.q = q;
    let speeds: Vec<f64> = corners()
        .iter()
        .map(|&(x, y)| {
            let d =
                c.decode::<Defaults, f64>((x + 0.5) / 1.0, (y + 3f64.sqrt() / 2.0) / 3f64.sqrt());
            d.ic.p[2][0].hypot(d.ic.p[2][1])
        })
        .collect();
    let ratio = speeds.iter().cloned().fold(0.0, f64::max)
        / speeds.iter().cloned().fold(f64::MAX, f64::min);
    let want = p.speed_spread();
    println!("region_d_velocity_presets: speed ratio {ratio:.6} against √(ℓmax/ℓmin) = {want:.6}");
    assert!(
        (ratio - want).abs() <= 8.0 * EPS * want,
        "the speed ratio is not √(ℓmax/ℓmin): {ratio} against {want}"
    );
    assert!((want - 1.19).abs() < 0.005);
}

fn check_statement(f: Fault) {
    let p = RegionD::equal(Velocities::Eq3);
    let text = if f == Fault::NoStatement {
        String::new()
    } else {
        p.statement()
    };
    assert!(
        text.contains("19%"),
        "the statement does not name the spread"
    );
    assert!(RegionD::equal(Velocities::Rest)
        .statement()
        .contains("rest"));
}

#[test]
fn region_d_velocity_presets() {
    check_eq3(Fault::None);
}
negative_control!(
    region_d_velocity_presets,
    "eq. 3 applied after canonicalising",
    expected = "papers' units are off",
    check_eq3(Fault::AfterCanonical)
);

#[test]
fn region_d_velocity_presets_statement() {
    check_statement(Fault::None);
}
negative_control!(
    region_d_velocity_presets_statement,
    "the statement dropped",
    expected = "does not name the spread",
    check_statement(Fault::NoStatement)
);
