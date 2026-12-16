//! Slope tiers: every chart declares one, an exact slope is the decode's `J_D` at `Dual` and agrees with a central
//! difference, and the footprint of a kink site is flagged.
//!
//! - `slope_tiers_declared`: every chart of `REGISTRY` declares exactly one tier; a tier-3 chart is accepted with no
//!   slope and no kink. Control: a table with one chart's tier removed is reported.
//! - `slope_tiers_value_is_the_f64_decode`: the dual decode's value part is the f64 decode's, bit for bit, so a slope
//!   is the slope of the decode the integrator uses. Control: a value one ulp off is caught by the same comparison.
//! - `slope_tiers_measurement_b`: measurement M-B, below.
//! - `slope_tiers_kink_flag`: the footprint of a point on a listed site is flagged, one far from every site is not.
//!   Control: a chart listing no site flags nothing.
//!
//! **Measurement M-B.** For each tier-1 chart at each point of `POINTS` (inside the chart's valid square, flagged by no
//! site at half-width `FOOTPRINT`, larger than every step taken), each of the 15 components of `(m, r, p)` and each of
//! the two columns (`u` and `v`): the dual slope against a central difference at `h = ε^{1/3}·max(1, |x|)` in f64 (the
//! step actually taken, `(x+h) − (x−h)`). Criterion, fixed before measuring, per column and component:
//!
//! `|dual − difference| ≤ SAFETY·(h²·MARGIN·F3/6 + ε·F0/h)`
//!
//! the difference's own truncation plus its rounding, each of order `ε^{2/3}`. `F0 = max(1, |f|)` at the point. `F3`
//! bounds `|f'''|` and is derived, not set: it is the second difference of the exact (dual) slopes along the column at
//! `±g` (`g = G = 1e-3` and `2G`, the larger taken), `|s(x+g) − 2s(x) + s(x−g)|/g²`, which is `f'''` to `O(g²·f⁽⁵⁾)`
//! and rounds at `ε·|s|/g²` (1e-10), neither a function of the difference it bounds; `MARGIN = 4` covers `f'''` moving
//! over the step `h ≪ g` and the second difference's own `O(g²)` error. `SAFETY = 2` is the slack for the dual's own
//! rounding. A second criterion needs no bound: a central difference is second order, so at the steps `1e-3` and `1e-4`
//! its error against the exact slope falls by 100 (within a factor 2), for every component whose error at `1e-3` is
//! over `1e-6`. A wrong slope does not converge to the difference. The control flips the sign of a column whose norm is
//! at least 100 times the tolerance, and must fail.

use kernel::chart::burrau::{Burrau, EuclidPlane};
use kernel::chart::burrau_acute::{BurrauThetaK, BurrauThetaLz};
use kernel::chart::construction::{HeldLz, RestStart};
use kernel::chart::invariant::Invariant;
use kernel::chart::mixed::{Alpha, PRhoX};
use kernel::chart::{
    BurrauThetaDeltaM, Chart, ChartOut, InvariantLE, InvariantLK, Latent, MassSimplex, Mixed,
    ShapeMap, ShapeSphere, ValidationResult, REGISTRY,
};
use kernel::decode::{Decoded, Ic};
use kernel::dual::Dual;
use kernel::generated::links::Defaults;
use kernel::slope::{
    declaration, exact, flag, line_jumps, undeclared_in, Cause, Declaration, Hit, Kink, Site, Tier,
    DECLARATIONS,
};
use std::collections::BTreeSet;

use validation::negative_control;

const G: f64 = 1e-3;
const MARGIN: f64 = 4.0;
const SAFETY: f64 = 2.0;
const FOOTPRINT: f64 = 1e-3;
/// A declaration listing a pole and no geometry: `flag` reads the decode alone.
const SITELESS: Declaration = Declaration {
    chart: "probe",
    tier: Some(Tier::Exact),
    kinks: &[Kink::Pole],
    sites: &[],
};
const POINTS: [(f64, f64); 3] = [(0.37, 0.61), (0.30, 0.40), (0.12, 0.77)];

fn components(ic: &Ic<f64>) -> [f64; 15] {
    let mut c = [0.0; 15];
    c[..3].copy_from_slice(&ic.m);
    for i in 0..3 {
        c[3 + 2 * i] = ic.r[i][0];
        c[4 + 2 * i] = ic.r[i][1];
        c[9 + 2 * i] = ic.p[i][0];
        c[10 + 2 * i] = ic.p[i][1];
    }
    c
}

fn decoded<C: Chart<Param = f64>>(c: &C, u: f64, v: f64) -> [f64; 15] {
    components(&c.decode::<Defaults, f64>(u, v).ic)
}

/// The central difference of the decode along `u` (`axis` 0) or `v` (1), the step as the criterion states it.
fn difference<C: Chart<Param = f64>>(c: &C, u: f64, v: f64, axis: usize) -> ([f64; 15], f64) {
    let x = if axis == 0 { u } else { v };
    let h = f64::EPSILON.cbrt() * x.abs().max(1.0);
    let at = |x: f64| {
        if axis == 0 {
            decoded(c, x, v)
        } else {
            decoded(c, u, x)
        }
    };
    let (up, down) = (x + h, x - h);
    let (a, b) = (at(up), at(down));
    let span = up - down;
    let mut col = [0.0; 15];
    for k in 0..15 {
        col[k] = (a[k] - b[k]) / span;
    }
    (col, h)
}

/// `|f'''|` of every component along `axis` at `(u, v)`, from the second difference of the exact slopes at `±g`, the
/// larger of `g = G` and `g = 2G` (the module's note).
fn third<C: Chart<Param = f64>>(c: &C, (u, v): (f64, f64), axis: usize) -> [f64; 15] {
    let column = |s: f64| {
        let (_, su, sv) = if axis == 0 {
            exact::<Defaults, C>(c, u + s, v)
        } else {
            exact::<Defaults, C>(c, u, v + s)
        };
        if axis == 0 {
            su
        } else {
            sv
        }
    };
    let centre = column(0.0);
    let mut worst = [0.0; 15];
    for g in [G, 2.0 * G] {
        let (up, down) = (column(g), column(-g));
        for k in 0..15 {
            worst[k] = f64::max(
                worst[k],
                (up[k] - 2.0 * centre[k] + down[k]).abs() / (g * g),
            );
        }
    }
    worst
}

fn tolerance(h: f64, f3: f64, f: f64) -> f64 {
    SAFETY * (h * h * MARGIN * f3 / 6.0 + f64::EPSILON * f.abs().max(1.0) / h)
}

/// The difference's error against the exact slope at a given step, per component.
fn error_at<C: Chart<Param = f64>>(
    c: &C,
    (u, v): (f64, f64),
    axis: usize,
    h: f64,
    slope: &[f64; 15],
) -> [f64; 15] {
    let at = |s: f64| {
        if axis == 0 {
            decoded(c, u + s, v)
        } else {
            decoded(c, u, v + s)
        }
    };
    let (a, b) = (at(h), at(-h));
    let mut e = [0.0; 15];
    for k in 0..15 {
        e[k] = ((a[k] - b[k]) / (2.0 * h) - slope[k]).abs();
    }
    e
}

/// Every exact slope of `c` at `POINTS`, against the difference; `flip` flips the `u` column's sign (the control).
fn check_slopes<C: Chart<Param = f64>>(name: &str, c: &C, flip: bool) {
    for (u, v) in POINTS {
        assert!(
            matches!(c.validate(u, v), ValidationResult::Valid)
                && c.decode::<Defaults, f64>(u, v).degenerate.is_none(),
            "{name} at ({u}, {v}) is not a valid decode"
        );
        let site = flag::<Defaults, C>(c, &SITELESS, u, v, FOOTPRINT);
        assert_eq!(
            site, None,
            "{name} at ({u}, {v}) is within a site's footprint: {site:?}"
        );
        let (_, mut su, sv) = exact::<Defaults, C>(c, u, v);
        if flip {
            su = su.map(|x| -x);
        }
        for (axis, slope) in [(0, su), (1, sv)] {
            let (diff, h) = difference(c, u, v, axis);
            let (f3, value) = (third(c, (u, v), axis), decoded(c, u, v));
            let tol = |k: usize| tolerance(h, f3[k], value[k]);
            for k in 0..15 {
                let tol = tol(k);
                let err = (slope[k] - diff[k]).abs();
                assert!(
                    err <= tol,
                    "{name} at ({u}, {v}) column {axis} component {k}: dual {} against difference {} off by {err:e}, over {tol:e}",
                    slope[k],
                    diff[k]
                );
            }
            if !flip {
                let coarse = error_at(c, (u, v), axis, 1e-3, &slope);
                let fine = error_at(c, (u, v), axis, 1e-4, &slope);
                for k in 0..15 {
                    if coarse[k] > 1e-6 {
                        let ratio = coarse[k] / fine[k];
                        assert!(
                            (50.0..=200.0).contains(&ratio),
                            "{name} at ({u}, {v}) column {axis} component {k}: the difference's error falls by {ratio}, not 100"
                        );
                    }
                }
            }
            if flip {
                let norm = slope.iter().map(|x| x * x).sum::<f64>().sqrt();
                let largest = (0..15).map(tol).fold(0.0, f64::max);
                assert!(
                    norm >= 100.0 * largest || axis == 1,
                    "{name}: the flipped column is too small for a control"
                );
            }
        }
    }
}

fn sphere(map: ShapeMap) -> ShapeSphere<f64> {
    ShapeSphere {
        map,
        n0: [1.0, 0.0, 0.0],
        e1: [0.0, 1.0, 0.0],
        e2: [0.0, 0.0, 1.0],
        scale: 1.0,
        inertia: 1.0,
        phase: 0.0,
        z_mass: [0.3, -0.4],
        z_mom: [0.2, -0.1, 0.15, 0.05],
    }
}

fn mixed() -> Mixed<Alpha, PRhoX, f64> {
    Mixed::new(
        [0.3, -0.5, 0.2, -0.1, 0.15, 0.05, 0.7, -0.4],
        [0.05, 1.5],
        [-1.8, 1.8],
    )
}

fn invariant() -> InvariantLE<f64> {
    InvariantLE(Invariant {
        z_cfg: [0.3, -0.5],
        z_mass: [0.7, -0.4],
        k_max: 1.0,
        gamma_k: 1.5,
    })
}

fn simplex() -> MassSimplex<f64> {
    MassSimplex {
        nu0: 0.5,
        eps_m: 1e-4,
    }
}

fn euclid() -> EuclidPlane<f64> {
    EuclidPlane {
        m_range: [1.0, 32.0],
        nu_range: [1.0 / 32.0, 31.0 / 32.0],
    }
}

fn burrau() -> Burrau<f64> {
    Burrau {
        nu_range: [0.1, 0.9],
        k_max: 1.0,
        gamma_k: 1.5,
    }
}

fn latent() -> Latent<f64> {
    Latent {
        z0: [0.3, -0.5, 0.2, -0.1, 0.15, 0.05, 0.7, -0.4],
        q1: [1.0, 0.2, 0.0, 0.5, 0.0, 0.0, 0.3, 0.0],
        q2: [0.0, 0.5, 0.4, 0.0, 0.0, 0.3, 0.0, 0.2],
    }
}

fn invariant_lk() -> InvariantLK<f64> {
    InvariantLK(invariant().0)
}

fn theta_k() -> HeldLz<BurrauThetaK<f64>, f64> {
    HeldLz::new(BurrauThetaK {
        theta_range: [0.2, std::f64::consts::FRAC_PI_4],
        k_max: 1.0,
        gamma_k: 1.5,
    })
}

fn theta_lz() -> BurrauThetaLz<f64> {
    BurrauThetaLz {
        theta_range: [0.2, std::f64::consts::FRAC_PI_4],
        k: 0.5,
        lz_fraction: 1.0,
    }
}

fn delta_m() -> RestStart<BurrauThetaDeltaM<f64>, f64> {
    RestStart::new(BurrauThetaDeltaM {
        theta_range: [0.2, std::f64::consts::FRAC_PI_4],
        m_target: BurrauThetaDeltaM::equal_masses(),
    })
}

fn all_slopes(flip: bool) {
    check_slopes("Latent", &latent(), flip);
    check_slopes("InvariantLK", &invariant_lk(), flip);
    check_slopes("BurrauThetaK", &theta_k(), flip);
    check_slopes("BurrauThetaLz", &theta_lz(), flip);
    check_slopes("BurrauThetaDeltaM", &delta_m(), flip);
    check_slopes(
        "ShapeSphere (spherical)",
        &sphere(ShapeMap::Spherical),
        flip,
    );
    check_slopes(
        "ShapeSphere (exponential)",
        &sphere(ShapeMap::Exponential),
        flip,
    );
    check_slopes("Mixed", &mixed(), flip);
    check_slopes("InvariantLE", &invariant(), flip);
    check_slopes("MassSimplex", &simplex(), flip);
    check_slopes("EuclidPlane", &euclid(), flip);
    check_slopes("Burrau", &burrau(), flip);
}

#[test]
fn slope_tiers_measurement_b() {
    all_slopes(false);
}

negative_control!(
    slope_tiers_measurement_b,
    "a column of the opposite sign differs from the central difference by twice its size, so it must fail",
    expected = "off by",
    {
        all_slopes(true);
    }
);

fn declared(table: &[Declaration]) {
    let missing: Vec<&str> = undeclared_in(table).collect();
    assert!(
        missing.is_empty(),
        "charts with no declared slope tier: {missing:?}"
    );
    for d in table {
        assert!(
            d.tier != Some(Tier::None) || d.kinks.is_empty(),
            "{}: a tier-3 chart has no slope, so no site to flag",
            d.chart
        );
    }
}

#[test]
fn slope_tiers_declared() {
    declared(&DECLARATIONS);
    for name in REGISTRY {
        assert!(declaration(name).is_some(), "{name} has no declaration");
    }
    // A tier-3 chart is accepted with no slope.
    let mut table = DECLARATIONS;
    table[1] = Declaration {
        tier: Some(Tier::None),
        kinks: &[],
        sites: &[],
        ..table[1]
    };
    declared(&table);
}

negative_control!(
    slope_tiers_declared,
    "a table with one chart's tier removed is reported",
    expected = "no declared slope tier",
    {
        let mut table = DECLARATIONS;
        table[2] = Declaration {
            tier: None,
            ..table[2]
        };
        declared(&table);
    }
);

fn value_is_f64(nudge: bool) {
    for (u, v) in POINTS {
        let c = sphere(ShapeMap::Spherical);
        let dual: Decoded<Dual> = c.decode::<Defaults, Dual>(Dual::variable(u), Dual::constant(v));
        let plain = c.decode::<Defaults, f64>(u, v);
        let mut got = components(&Ic {
            m: dual.ic.m.map(|x| x.v),
            r: dual.ic.r.map(|r| r.map(|x| x.v)),
            p: dual.ic.p.map(|p| p.map(|x| x.v)),
        });
        if nudge {
            got[3] = f64::from_bits(got[3].to_bits() + 1);
        }
        for (k, (a, b)) in got.iter().zip(components(&plain.ic)).enumerate() {
            assert_eq!(
                a.to_bits(),
                b.to_bits(),
                "component {k} differs in its bits"
            );
        }
    }
}

#[test]
fn slope_tiers_value_is_the_f64_decode() {
    value_is_f64(false);
}

negative_control!(
    slope_tiers_value_is_the_f64_decode,
    "a value one ulp off is a different decode, so it must fail",
    expected = "differs in its bits",
    {
        value_is_f64(true);
    }
);

#[test]
fn slope_tiers_kink_flag() {
    let sites = declaration("ShapeSphere").unwrap();
    // The sphere's pole, `n = −n₀` at `(0.5, 0.5)`, where the slope is 1e17: the footprint meets it. The exponential
    // map's `r = 0` is `n = n₀` at the same point, where the slope is NaN.
    let pole = flag::<Defaults, _>(&sphere(ShapeMap::Spherical), sites, 0.5, 0.5, FOOTPRINT);
    assert!(pole.is_some(), "the footprint of the pole is not flagged");
    let origin = flag::<Defaults, _>(&sphere(ShapeMap::Exponential), sites, 0.5, 0.5, FOOTPRINT);
    assert!(origin.is_some(), "the footprint of `r = 0` is not flagged");
    // A footprint of the first measurement point meets no site, on either map.
    for map in [ShapeMap::Spherical, ShapeMap::Exponential] {
        let inside = flag::<Defaults, _>(&sphere(map), sites, 0.37, 0.61, FOOTPRINT);
        assert_eq!(inside, None, "an interior point is flagged as {inside:?}");
    }
}

negative_control!(
    slope_tiers_kink_flag,
    "a chart that lists no site flags nothing at its pole, so the test must fail",
    expected = "is not flagged",
    {
        let sph = sphere(ShapeMap::Spherical);
        let bare = Declaration {
            kinks: &[],
            sites: &[],
            ..*declaration("ShapeSphere").unwrap()
        };
        let at_pole = flag::<Defaults, _>(&sph, &bare, 0.5, 0.5, FOOTPRINT);
        assert!(
            at_pole.is_some(),
            "the footprint of the pole is not flagged"
        );
    }
);

/// A chart with a finite-jump kink: `z₀ = |u − ½|`, whose slope goes from −1 to +1 at `u = ½` and stays finite, so no
/// non-finite or large slope marks it.
struct Fold;

impl Chart for Fold {
    type Param = f64;

    fn map<F: kernel::chart::Float + From<f64>>(&self, u: F, v: F) -> ChartOut<F> {
        let half = <F as From<f64>>::from(0.5);
        let z = |x: f64| <F as From<f64>>::from(x);
        ChartOut {
            z: kernel::decode::Latent::new([
                (u - half).abs(),
                v - half,
                z(0.2),
                z(-0.1),
                z(0.15),
                z(0.05),
                z(0.1),
                z(-0.1),
            ]),
        }
    }

    fn name(&self) -> &str {
        "Fold"
    }

    fn validate(&self, _u: f64, _v: f64) -> ValidationResult {
        ValidationResult::Valid
    }
}

fn fold_site(u: f64, _v: f64, h: f64) -> bool {
    (u - 0.5).abs() <= h
}

const FOLD: Declaration = Declaration {
    chart: "Fold",
    tier: Some(Tier::Exact),
    kinks: &[Kink::OrderSwitch],
    sites: &[Site {
        kink: Kink::OrderSwitch,
        meets: fold_site,
    }],
};

/// A footprint straddling the fold, `u = ½ ± FOOTPRINT/2`, is flagged by the declared site; the same chart with its
/// declaration removed is not, because the slope is finite and the decode valid on both sides. A footprint clear of
/// the fold is not flagged either way.
#[test]
fn slope_tiers_finite_jump_flag() {
    let (_, left, _) = exact::<Defaults, _>(&Fold, 0.5 - FOOTPRINT, 0.4);
    let (_, right, _) = exact::<Defaults, _>(&Fold, 0.5 + FOOTPRINT, 0.4);
    let jump = left
        .iter()
        .zip(&right)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f64::max);
    assert!(
        jump > 1e-3 && left.iter().chain(&right).all(|x| x.is_finite()),
        "the fold's slope jumps by {jump:e}, finite"
    );
    let at = flag::<Defaults, _>(&Fold, &FOLD, 0.5 + 0.4 * FOOTPRINT, 0.4, FOOTPRINT);
    assert_eq!(
        at.and_then(|h| h.kink),
        Some(Kink::OrderSwitch),
        "the footprint straddling the fold is not flagged"
    );
    let clear = flag::<Defaults, _>(&Fold, &FOLD, 0.8, 0.4, FOOTPRINT);
    assert_eq!(
        clear, None,
        "a footprint clear of the fold is flagged as {clear:?}"
    );
}

negative_control!(
    slope_tiers_finite_jump_flag,
    "the declaration removed, the fold's footprint is not flagged, so the test must fail",
    expected = "is not flagged",
    {
        let bare = Declaration {
            kinks: &[],
            sites: &[],
            ..FOLD
        };
        let at = flag::<Defaults, _>(&Fold, &bare, 0.5 + 0.4 * FOOTPRINT, 0.4, FOOTPRINT);
        assert_eq!(
            at.and_then(|h| h.kink),
            Some(Kink::OrderSwitch),
            "the footprint straddling the fold is not flagged"
        );
    }
);

/// The kink's offset from the footprint's centre, in units of `h`, swept over `(0, 1)`: every offset below 1 is a
/// footprint the kink lies in, so every one must flag. Criterion, written before the run: with the `Site` removed and
/// the kink still declared, `flag` returns a `Jump` for the fold at each offset, on either side of the centre, and with
/// the declaration removed it returns nothing.
const OFFSETS: [f64; 8] = [0.05, 0.1, 0.25, 0.4, 0.6, 0.7, 0.9, 0.99];

/// What the fold's jump reports: the cause, and the one declared kink, which has no site.
const JUMP: Hit = Hit {
    cause: Cause::Jump,
    kink: Some(Kink::OrderSwitch),
};

const FOLD_NO_SITE: Declaration = Declaration { sites: &[], ..FOLD };

/// The centre-based criterion: the spread of the slope at `h` against the spread at `h/2` about the same centre, a jump
/// where the smaller is at least 0.75 of the larger. It sees only a kink within `h/2` of the centre.
fn centre_criterion(chart: &Fold, u: f64, v: f64, h: f64) -> bool {
    let spread = |h: f64| {
        let (_, cu, cv) = exact::<Defaults, _>(chart, u, v);
        let mut worst = 0.0f64;
        for du in [-h, 0.0, h] {
            for dv in [-h, 0.0, h] {
                let (_, su, sv) = exact::<Defaults, _>(chart, u + du, v + dv);
                for k in 0..15 {
                    worst = worst
                        .max((su[k] - cu[k]).abs() / cu[k].abs().max(1.0))
                        .max((sv[k] - cv[k]).abs() / cv[k].abs().max(1.0));
                }
            }
        }
        worst
    };
    let wide = spread(h);
    wide > 1e-9 && spread(0.5 * h) >= 0.75 * wide
}

fn fold_offsets(decl: &Declaration, old: bool) {
    for h in [FOOTPRINT, 1e-2] {
        for offset in OFFSETS {
            for sign in [-1.0, 1.0] {
                let u = 0.5 + sign * offset * h;
                let hit = if old {
                    centre_criterion(&Fold, u, 0.4, h).then_some(JUMP)
                } else {
                    flag::<Defaults, _>(&Fold, decl, u, 0.4, h)
                };
                assert_eq!(
                    hit,
                    Some(JUMP),
                    "the fold at {sign}·{offset}·h from the centre, h = {h}, is not flagged"
                );
            }
        }
    }
}

#[test]
fn slope_tiers_jump_anywhere_in_the_footprint() {
    fold_offsets(&FOLD_NO_SITE, false);
    // Smooth curvature is not a jump: a footprint clear of the fold, whose slope is constant, and one of a smooth
    // chart.
    assert_eq!(
        flag::<Defaults, _>(&Fold, &FOLD_NO_SITE, 0.8, 0.4, FOOTPRINT),
        None
    );
    assert_eq!(
        flag::<Defaults, _>(
            &sphere(ShapeMap::Spherical),
            &SITELESS,
            0.37,
            0.61,
            FOOTPRINT
        ),
        None
    );
}

negative_control!(
    slope_tiers_jump_anywhere_in_the_footprint,
    "the centre-based criterion misses a kink between h/2 and h from the centre, so the test must fail",
    expected = "0.6·h from the centre",
    {
        // Pinned: it sees the kink at 0.4h and loses it at 0.6h.
        assert!(
            centre_criterion(&Fold, 0.5 + 0.4 * FOOTPRINT, 0.4, FOOTPRINT),
            "the centre-based criterion misses 0.4h"
        );
        fold_offsets(&FOLD_NO_SITE, true);
    }
);

/// Only a declared kink is searched: the fold with its declaration removed flags at no offset.
#[test]
fn slope_tiers_jump_needs_the_declaration() {
    let bare = Declaration {
        kinks: &[],
        ..FOLD_NO_SITE
    };
    for offset in OFFSETS {
        let at = flag::<Defaults, _>(&Fold, &bare, 0.5 + offset * FOOTPRINT, 0.4, FOOTPRINT);
        assert_eq!(at, None, "{offset}·h: flagged with no declaration");
    }
}

negative_control!(
    slope_tiers_jump_needs_the_declaration,
    "with the declaration removed nothing flags, so asking for a flag must fail",
    expected = "is not flagged",
    {
        let bare = Declaration {
            kinks: &[],
            ..FOLD_NO_SITE
        };
        fold_offsets(&bare, false);
    }
);

/// `line_jumps` on slopes sampled at five points: a unit step in each of the four gaps and exactly on a sample (which
/// takes one side's value) is a jump; a line, a quadratic with its vertex in the middle and one with its vertex at the
/// edge are not, and neither is rounding-level change. Criterion, written before the run.
fn lines() -> Vec<(&'static str, [f64; 5], bool)> {
    let q = |vertex: f64| [-1.0, -0.5, 0.0, 0.5, 1.0].map(|t: f64| (t - vertex) * (t - vertex));
    vec![
        ("step in gap 0", [0.0, 1.0, 1.0, 1.0, 1.0], true),
        ("step in gap 1", [0.0, 0.0, 1.0, 1.0, 1.0], true),
        ("step in gap 2", [0.0, 0.0, 0.0, 1.0, 1.0], true),
        ("step in gap 3", [0.0, 0.0, 0.0, 0.0, 1.0], true),
        ("kink on sample 1", [0.0, 0.5, 1.0, 1.0, 1.0], true),
        ("kink on sample 2", [-1.0, -1.0, 0.0, 1.0, 1.0], true),
        ("kink on sample 3", [0.0, 0.0, 0.0, 0.5, 1.0], true),
        ("line", [0.0, 0.25, 0.5, 0.75, 1.0], false),
        ("quadratic, vertex at the centre", q(0.0), false),
        ("quadratic, vertex at the edge", q(1.0), false),
        ("rounding", [1.0, 1.0 + 1e-15, 1.0, 1.0 - 1e-15, 1.0], false),
    ]
}

/// A range-against-range rule: a jump where one half's range is at least 0.75 of the whole range.
#[cfg(feature = "controls")]
fn range_rule(line: &[f64; 5]) -> bool {
    let range = |s: &[f64]| {
        s.iter().fold(0.0f64, |m, x| m.max(*x)) - s.iter().fold(f64::MAX, |m, x| m.min(*x))
    };
    let whole = range(line);
    whole > 1e-9 && range(&line[..3]).max(range(&line[2..])) >= 0.75 * whole
}

fn check_lines(rule: fn(&[f64; 5]) -> bool, only: &str) {
    for (name, line, jump) in lines() {
        if name.starts_with(only) {
            assert_eq!(rule(&line), jump, "{name}: {line:?}");
        }
    }
}

#[test]
fn slope_tiers_line_jumps() {
    check_lines(line_jumps, "");
}

negative_control!(
    slope_tiers_line_jumps,
    "a range-against-range rule reads a smooth quadratic as a jump, so the table must fail",
    expected = "quadratic, vertex at the",
    {
        check_lines(range_rule, "quadratic");
    }
);

/// The canonicalisation at the sites it skips as no-ops (`I = 1`, the centre of mass at 0, `ρ_y = 0`): the decode as
/// it comes. Criterion, fixed before measuring: each of the 15 outputs `(r, p)` and `φ`, `I_in`, `λ̃_y`, along each of
/// the 15 input components, the dual slope within `tolerance` (the module's note: `F3` derived from the second
/// difference of the smooth slopes) of the central difference at `h = ε^{1/3}·max(1, |x|)`, which steps off the sites
/// on both sides. Control: `canonicalise_branches`, the skipping path, whose slope must fail.
fn canon_sites(skipping: bool) {
    use kernel::canon::{canonicalise, canonicalise_branches, Canonical};
    use kernel::decode::{decode, Latent as Controls};
    let outputs = |c: &Canonical<f64>| {
        let mut o = [0.0; 18];
        for i in 0..3 {
            o[2 * i] = c.ic.r[i][0];
            o[2 * i + 1] = c.ic.r[i][1];
            o[6 + 2 * i] = c.ic.p[i][0];
            o[7 + 2 * i] = c.ic.p[i][1];
        }
        (o[12], o[13], o[14]) = (c.phi, c.i_in, c.lambda_t_y);
        o
    };
    let duals = |c: &Canonical<Dual>| {
        let mut o = [Dual::default(); 18];
        for i in 0..3 {
            o[2 * i] = c.ic.r[i][0];
            o[2 * i + 1] = c.ic.r[i][1];
            o[6 + 2 * i] = c.ic.p[i][0];
            o[7 + 2 * i] = c.ic.p[i][1];
        }
        (o[12], o[13], o[14]) = (c.phi, c.i_in, c.lambda_t_y);
        o
    };
    let ic = decode::<Defaults, f64>(&Controls::new([
        0.3, -0.5, 0.2, -0.1, 0.15, 0.05, 0.1, -0.1,
    ]))
    .ic;
    assert_eq!(ic.r[0][1], ic.r[1][1], "the decode keeps ρ on +x");
    let flat = |ic: &Ic<f64>| {
        let mut c = [0.0; 15];
        c[..3].copy_from_slice(&ic.m);
        for i in 0..3 {
            c[3 + 2 * i] = ic.r[i][0];
            c[4 + 2 * i] = ic.r[i][1];
            c[9 + 2 * i] = ic.p[i][0];
            c[10 + 2 * i] = ic.p[i][1];
        }
        c
    };
    let unflat = |c: &[f64; 15]| Ic {
        m: [c[0], c[1], c[2]],
        r: [[c[3], c[4]], [c[5], c[6]], [c[7], c[8]]],
        p: [[c[9], c[10]], [c[11], c[12]], [c[13], c[14]]],
    };
    let base = flat(&ic);
    // The dual slopes of the outputs along component `k` at the input `at`, by the smooth path or, for the control, the
    // skipping one.
    let slopes_at = |at: &[f64; 15], k: usize, skipping: bool| {
        let seed = |i: usize| {
            if i == k {
                Dual::variable(at[i])
            } else {
                Dual::constant(at[i])
            }
        };
        let sd = Ic {
            m: [seed(0), seed(1), seed(2)],
            r: [[seed(3), seed(4)], [seed(5), seed(6)], [seed(7), seed(8)]],
            p: [
                [seed(9), seed(10)],
                [seed(11), seed(12)],
                [seed(13), seed(14)],
            ],
        };
        duals(&if skipping {
            canonicalise_branches(&sd)
        } else {
            canonicalise(&sd)
        })
        .map(|d| d.d)
    };
    for k in 0..15 {
        let dual = slopes_at(&base, k, skipping);
        let h = f64::EPSILON.cbrt() * base[k].abs().max(1.0);
        let (mut up, mut down) = (base, base);
        up[k] += h;
        down[k] -= h;
        let (a, b) = (
            outputs(&canonicalise(&unflat(&up))),
            outputs(&canonicalise(&unflat(&down))),
        );
        let value = outputs(&canonicalise(&unflat(&base)));
        // `F3`: the second difference of the smooth slopes at `±g`, the larger of `g = G` and `2G`.
        let mut f3 = [0.0f64; 18];
        for g in [G, 2.0 * G] {
            let (mut hi, mut lo) = (base, base);
            hi[k] += g;
            lo[k] -= g;
            let (s_hi, s_lo) = (slopes_at(&hi, k, false), slopes_at(&lo, k, false));
            let s_mid = slopes_at(&base, k, false);
            for o in 0..18 {
                f3[o] = f3[o].max((s_hi[o] - 2.0 * s_mid[o] + s_lo[o]).abs() / (g * g));
            }
        }
        for o in 0..15 {
            let tol = tolerance(h, f3[o], value[o]);
            let difference = (a[o] - b[o]) / (up[k] - down[k]);
            let err = (dual[o] - difference).abs();
            assert!(err <= tol, "canonical output {o} along component {k}: dual {} against difference {difference}, off by {err:e}, over {tol:e}", dual[o]);
        }
    }
}

#[test]
fn slope_tiers_canon_sites() {
    canon_sites(false);
}

negative_control!(
    slope_tiers_canon_sites,
    "the skipping path's slope at the sites is not the smooth one, so the test must fail",
    expected = "off by",
    {
        canon_sites(true);
    }
);

/// Per chart, the footprints of half-width `SURVEY_H` on a 21 × 21 grid of the unit square (centre and edges included)
/// that `flag` reports, under the chart's declaration (or with it removed, the control): the kinks they are attributed
/// to, and how many hits it could not attribute (a hit on a chart that declares several kinks without a site). A kink
/// that no footprint of the grid meets is not located here and is listed so in the PR, not counted as flagged.
const SURVEY_H: f64 = 0.01;

fn survey_chart<C: Chart<Param = f64>>(
    name: &str,
    c: &C,
    removed: bool,
) -> (BTreeSet<String>, usize) {
    let decl = declaration(name).unwrap();
    let decl = if removed {
        Declaration {
            kinks: &[],
            sites: &[],
            ..*decl
        }
    } else {
        *decl
    };
    let (mut kinks, mut unattributed) = (BTreeSet::new(), 0);
    for i in 0..=20 {
        for j in 0..=20 {
            let (u, v) = (f64::from(i) / 20.0, f64::from(j) / 20.0);
            if let Some(h) = flag::<Defaults, _>(c, &decl, u, v, SURVEY_H) {
                match h.kink {
                    Some(k) => kinks.insert(format!("{k:?}")),
                    None => {
                        unattributed += 1;
                        false
                    }
                };
            }
        }
    }
    (kinks, unattributed)
}

fn survey(removed: bool) -> Vec<(&'static str, BTreeSet<String>, usize)> {
    let row = |name: &'static str, (k, n): (BTreeSet<String>, usize)| (name, k, n);
    vec![
        row("Latent", survey_chart("Latent", &latent(), removed)),
        row(
            "ShapeSphere",
            survey_chart("ShapeSphere", &sphere(ShapeMap::Spherical), removed),
        ),
        row("Burrau", survey_chart("Burrau", &burrau(), removed)),
        row(
            "EuclidPlane",
            survey_chart("EuclidPlane", &euclid(), removed),
        ),
        row(
            "BurrauThetaK",
            survey_chart("BurrauThetaK", &theta_k(), removed),
        ),
        row(
            "BurrauThetaLz",
            survey_chart("BurrauThetaLz", &theta_lz(), removed),
        ),
        row(
            "BurrauThetaDeltaM",
            survey_chart("BurrauThetaDeltaM", &delta_m(), removed),
        ),
        row(
            "InvariantLE",
            survey_chart("InvariantLE", &invariant(), removed),
        ),
        row(
            "InvariantLK",
            survey_chart("InvariantLK", &invariant_lk(), removed),
        ),
        row(
            "MassSimplex",
            survey_chart("MassSimplex", &simplex(), removed),
        ),
        row("Mixed", survey_chart("Mixed", &mixed(), removed)),
    ]
}

/// The kinks the survey locates: `validate` leaving `Valid` at the unit square's edge (the feasibility boundary) on the
/// six charts that list it, the pole and `r = 0` of the shape sphere at its centre (its sites), and the Euclid
/// plane's edge, whose hits are unattributed (it lists two kinks without a site). Nothing else is located: `k = 0`,
/// `warped_k` at `d = 0`, the normalise edges, the seed switches and `Mixed`'s pole meet no footprint of the grid. The
/// δm strip's boundary, a mass reaching 0, lies past the footprints of `[0.2, π/4]`: `θ` continues valid past `π/4`, and
/// the blend past `v = 0` and `v = 1` stays positive within `SURVEY_H`.
fn located() -> Vec<(&'static str, Vec<&'static str>)> {
    let edge = vec!["FeasibilityBoundary"];
    vec![
        ("Latent", vec![]),
        ("ShapeSphere", vec!["Pole"]),
        ("Burrau", edge.clone()),
        ("EuclidPlane", vec![]),
        ("BurrauThetaK", edge.clone()),
        ("BurrauThetaLz", edge.clone()),
        ("BurrauThetaDeltaM", vec![]),
        ("InvariantLE", edge.clone()),
        ("InvariantLK", edge.clone()),
        ("MassSimplex", edge),
        ("Mixed", vec![]),
    ]
}

fn check_survey(removed: bool) {
    for ((name, kinks, unattributed), (want_name, want)) in
        survey(removed).into_iter().zip(located())
    {
        assert_eq!(name, want_name);
        let want: BTreeSet<String> = if removed {
            BTreeSet::new()
        } else {
            want.iter().map(|k| (*k).to_owned()).collect()
        };
        assert_eq!(kinks, want, "{name}: the kinks located on it");
        if removed || name == "Latent" || name == "Mixed" {
            assert_eq!(unattributed, 0, "{name}: hits it cannot attribute");
        }
    }
}

#[test]
fn slope_tiers_kink_survey() {
    check_survey(false);
}

negative_control!(
    slope_tiers_kink_survey,
    "a survey with the declarations removed locates nothing, so the located set must differ",
    expected = "the kinks located on it",
    {
        // The survey of the declarations removed, held to the located set of the declared ones.
        for ((name, kinks, _), (_, want)) in survey(true).into_iter().zip(located()) {
            let want: BTreeSet<String> = want.iter().map(|k| (*k).to_owned()).collect();
            assert_eq!(kinks, want, "{name}: the kinks located on it");
        }
    }
);
