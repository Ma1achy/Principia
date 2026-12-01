//! Slope tiers of the primitive registry's rows.
//!
//! - `slope_tier_declared`: every row of the registry, and of a registry a caller adds rows to, declares a slope tier,
//!   so a row a later task adds with none is caught with no wiring of its own; an exact row carries the forward that
//!   gives its slope; a tier-3 row flags no kink site. Control: a tierless row registered fails.
//! - `slope_tier_exact_rows`: measurement M-B on each exact row at `PROBES`, along each of the state's 15 components
//!   (the three masses, six positions, six momenta, in that order): the dual forward's value is the f64 forward's
//!   within `1e-12·max(1, |f|)` (the same formula, summed in the same order), and its slope against the Richardson
//!   reference `(4·D(h) − D(2h))/3` of central differences at `h = 1e-3·max(1, |x|)` in f64, within
//!   `richardson_tolerance` (below): the reference's truncation plus its rounding, `F5` derived from the fourth difference
//!   of the exact slopes, criterion fixed before measuring; the probes have masses at least 0.15 and separations at least
//!   0.4. A second
//!   criterion needs no bound: a central difference is second order, so its error against the exact slope falls by 100
//!   (within a factor 2) from `h = 1e-3` to `1e-4`, for every component whose error at `1e-3` is over `1e-6`. Control:
//!   the slope of a component whose norm is at least 100 times the tolerance, sign flipped, fails.
//!   The probes are decodes moved off the encode's canonical-form sites (`generic`), so the difference is not the
//!   check of a site.
//! - `slope_tier_canon_sites`: at the decodes as they come, the encode rows' slopes are the smooth ones (below).

use engine::chart_authoring::registry::{flag, Registry, Row, Slope};
use kernel::decode::{decode, Ic, Latent};
use kernel::dual::Dual;
use kernel::generated::links::Defaults;
use kernel::slope::{Cause, Hit, Kink, Tier};
use validation::negative_control;

const G: f64 = 1e-3;
const MARGIN: f64 = 4.0;
const SAFETY: f64 = 2.0;
const TURN: f64 = 0.7;
const GROW: f64 = 1.3;
const SHIFT: [f64; 2] = [0.05, -0.03];
const KICK: [f64; 2] = [0.03, 0.01];
const PROBES: [[f64; 8]; 3] = [
    [0.3, -0.5, 0.2, -0.1, 0.15, 0.05, 0.1, -0.1],
    [-0.4, 0.6, -0.3, 0.2, 0.1, -0.2, -0.1, 0.15],
    [0.1, 0.9, 0.25, 0.3, -0.25, 0.1, 0.05, 0.1],
];

/// `ic` moved off the encode's sites: positions grown by `GROW` (so `I ≠ 1`) and shifted by `SHIFT` (centre of mass off
/// the origin), body 0's momentum kicked by `KICK` (`Σp ≠ 0`), then everything turned by `TURN` about the origin
/// (`ρ` off `+x`). The masses are unchanged.
fn generic(ic: &Ic<f64>) -> Ic<f64> {
    let (s, c) = TURN.sin_cos();
    let rot = |v: [f64; 2]| [c * v[0] - s * v[1], s * v[0] + c * v[1]];
    let mut r =
        ic.r.map(|v| [GROW * v[0] + SHIFT[0], GROW * v[1] + SHIFT[1]]);
    let mut p = ic.p;
    p[0] = [p[0][0] + KICK[0], p[0][1] + KICK[1]];
    r = r.map(rot);
    Ic {
        m: ic.m,
        r,
        p: p.map(rot),
    }
}

/// The probes' states, held to the module's note: masses at least 0.15, separations at least 0.4 and pairwise 0.05 apart.
fn probes() -> Vec<Ic<f64>> {
    PROBES
        .iter()
        .map(|z| {
            let ic = generic(&decode::<Defaults, f64>(&Latent::new(*z)).ic);
            let s = |i: usize, j: usize| {
                ((ic.r[i][0] - ic.r[j][0]).powi(2) + (ic.r[i][1] - ic.r[j][1]).powi(2)).sqrt()
            };
            let sep = [s(0, 1), s(0, 2), s(1, 2)];
            assert!(
                ic.m.iter().all(|m| *m >= 0.15),
                "probe {z:?}: masses {:?} below 0.15",
                ic.m
            );
            assert!(
                sep.iter().all(|r| *r >= 0.4),
                "probe {z:?}: separations {sep:?} below 0.4"
            );
            assert!(
                (0..3).all(|i| (i + 1..3).all(|j| (sep[i] - sep[j]).abs() >= 0.05)),
                "probe {z:?}: separations {sep:?} tie"
            );
            ic
        })
        .collect()
}

/// A bound hierarchical triple: the pair 0, 1 on a bound orbit about its centre of mass, body 2 on a bound orbit about
/// that, `Σp = 0`. The overlays that blank (`NaN`) off a bound hierarchy are measured here, since no `PROBES` state is
/// one.
fn hierarchy() -> Ic<f64> {
    let ic: Ic<f64> = Ic {
        m: [0.4, 0.4, 0.2],
        r: [[0.0, 0.0], [1.0, 0.0], [0.8, 8.0]],
        p: [[-0.035, -0.125], [0.005, 0.115], [0.03, 0.01]],
    };
    for axis in 0..2 {
        assert!(
            ic.p.iter().map(|p| p[axis]).sum::<f64>().abs() < 1e-15,
            "the hierarchy has Σp = 0"
        );
    }
    ic
}

/// The states a row is measured at: `PROBES`, or the hierarchy for a row that blanks off a bound hierarchy.
fn states_of(name: &str) -> Vec<Ic<f64>> {
    match name {
        "periapsis ratio" | "distance from Mardling–Aarseth" => vec![hierarchy()],
        _ => probes(),
    }
}

/// The state's 15 components, the order the module's note gives.
fn flat(ic: &Ic<f64>) -> [f64; 15] {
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

fn unflat(c: &[f64; 15]) -> Ic<f64> {
    Ic {
        m: [c[0], c[1], c[2]],
        r: [[c[3], c[4]], [c[5], c[6]], [c[7], c[8]]],
        p: [[c[9], c[10]], [c[11], c[12]], [c[13], c[14]]],
    }
}

/// `ic` with component `k` a dual variable and the rest constants.
fn seeded(ic: &Ic<f64>, k: usize) -> Ic<Dual> {
    let c = flat(ic);
    let d = |i: usize| {
        if i == k {
            Dual::variable(c[i])
        } else {
            Dual::constant(c[i])
        }
    };
    Ic {
        m: [d(0), d(1), d(2)],
        r: [[d(3), d(4)], [d(5), d(6)], [d(7), d(8)]],
        p: [[d(9), d(10)], [d(11), d(12)], [d(13), d(14)]],
    }
}

fn declared(registry: &Registry) {
    let bare: Vec<&str> = registry
        .rows()
        .iter()
        .filter(|r| r.slope.is_none())
        .map(|r| r.name)
        .collect();
    assert!(
        bare.is_empty(),
        "rows with no declared slope tier: {bare:?}"
    );
    for r in registry.rows() {
        let tier = r.slope.map(Slope::tier);
        assert!(
            tier != Some(Tier::None) || r.kinks.is_empty(),
            "{}: a tier-3 row flags no site",
            r.name
        );
    }
}

#[test]
fn slope_tier_declared() {
    declared(&Registry::standard());
    let tiered = Row {
        name: "a row a later task adds, with its tier",
        ..*Registry::standard().row("K").unwrap()
    };
    declared(&Registry::with([tiered]).unwrap());
}

negative_control!(
    slope_tier_declared,
    "a registered row with no declared tier is reported",
    expected = "no declared slope tier",
    {
        let tierless = Row {
            name: "a tierless row",
            slope: None,
            ..*Registry::standard().row("K").unwrap()
        };
        declared(&Registry::with([tierless]).unwrap());
    }
);

/// The tolerance of a central difference of `dual`'s row along component `k` at `base`, step `h`, the value there `f`:
/// `SAFETY·(h²·MARGIN·F3/6 + ε·max(1, |f|)/h)`, the difference's truncation plus its rounding. `F3` bounds `|f'''|` and
/// is derived, not set: the second difference of the exact slopes along `k` at `±g`, `|s(x+g) − 2s(x) + s(x−g)|/g²`,
/// the larger of `g = G` and `2G`, which is `f'''` to `O(g²·f⁽⁵⁾)` and is not a function of the difference it bounds;
/// `MARGIN` covers `f'''` moving over `h ≪ g` and that second difference's own error.
fn tolerance(
    dual: engine::chart_authoring::registry::DualForward,
    base: &[f64; 15],
    k: usize,
    h: f64,
    f: f64,
) -> f64 {
    let slope = |at: &[f64; 15]| dual(&seeded(&unflat(at), k)).d;
    let centre = slope(base);
    let mut f3 = 0.0f64;
    for g in [G, 2.0 * G] {
        let (mut up, mut down) = (*base, *base);
        up[k] += g;
        down[k] -= g;
        f3 = f3.max((slope(&up) - 2.0 * centre + slope(&down)).abs() / (g * g));
    }
    SAFETY * (h * h * MARGIN * f3 / 6.0 + f64::EPSILON * f.abs().max(1.0) / h)
}

/// The tolerance of the Richardson reference `(4·D(h) − D(2h))/3`, `D` the central difference. `D(h) = f' + h²f‴/6 +
/// h⁴f⁽⁵⁾/120 + …`, so the reference is `f' − h⁴f⁽⁵⁾/30 + …`, and its rounding is at most `(4/3 + 1/6)·ε·max(1, |f|)/h`:
/// `SAFETY·(MARGIN·h⁴·F5/30 + 1.5·ε·max(1, |f|)/h)`. `F5` is derived like `F3`: the fourth difference of the exact
/// slopes along `k` at `0, ±g, ±2g`, `|s₂ − 4s₁ + 6s₀ − 4s₋₁ + s₋₂|/g⁴`, the larger of `g = G` and `2G`.
fn richardson_tolerance(
    dual: engine::chart_authoring::registry::DualForward,
    base: &[f64; 15],
    k: usize,
    h: f64,
    f: f64,
) -> f64 {
    let slope = |j: f64, g: f64| {
        let mut at = *base;
        at[k] += j * g;
        dual(&seeded(&unflat(&at), k)).d
    };
    let mut f5 = 0.0f64;
    for g in [G, 2.0 * G] {
        let fourth = slope(2.0, g) - 4.0 * slope(1.0, g) + 6.0 * slope(0.0, g)
            - 4.0 * slope(-1.0, g)
            + slope(-2.0, g);
        f5 = f5.max(fourth.abs() / g.powi(4));
    }
    SAFETY * (MARGIN * h.powi(4) * f5 / 30.0 + 1.5 * f64::EPSILON * f.abs().max(1.0) / h)
}

fn check_rows(flip: bool) {
    let registry = Registry::standard();
    let mut checked = 0;
    for row in registry.rows() {
        let (Some(Slope::Exact(dual)), Some(forward)) = (row.slope, row.forward) else {
            continue;
        };
        for ic in states_of(row.name) {
            let base = flat(&ic);
            let value = forward(&ic);
            assert!(
                value.is_finite(),
                "{}: its measurement state is outside its domain",
                row.name
            );
            let at = |c: &[f64; 15]| forward(&unflat(c));
            for k in 0..15 {
                let got = dual(&seeded(&ic, k));
                assert!(
                    (got.v - value).abs() <= 1e-12 * value.abs().max(1.0),
                    "{} component {k}: dual value {} against forward {value}",
                    row.name,
                    got.v
                );
                let slope = if flip { -got.d } else { got.d };
                let difference = |h: f64| {
                    let (mut up, mut down) = (base, base);
                    up[k] += h;
                    down[k] -= h;
                    (at(&up) - at(&down)) / (up[k] - down[k])
                };
                // The reference is Richardson's at `G·max(1, |x|)`, not the central difference at `ε^{1/3}·max(1, |x|)`:
                // at that step the rounding of a forward that cancels (`a_out`: `½v² − M/r`) is most of the
                // difference's error, and the reference, not the dual, is the weak side.
                let h = G * base[k].abs().max(1.0);
                let reference = (4.0 * difference(h) - difference(2.0 * h)) / 3.0;
                let (err, tol) = (
                    (slope - reference).abs(),
                    richardson_tolerance(dual, &base, k, h, value),
                );
                assert!(
                    err <= tol,
                    "{} component {k}: dual {slope} against difference {reference} off by {err:e}, over {tol:e}",
                    row.name
                );
                if flip {
                    assert!(
                        got.d.abs() >= 100.0 * tol,
                        "{} component {k}: too small to be a control",
                        row.name
                    );
                } else {
                    let coarse = (got.d - difference(1e-3)).abs();
                    if coarse > 1e-6 {
                        let ratio = coarse / (got.d - difference(1e-4)).abs();
                        assert!(
                            (50.0..=200.0).contains(&ratio),
                            "{} component {k}: the difference's error falls by {ratio}, not 100",
                            row.name
                        );
                    }
                }
                checked += 1;
            }
        }
        if flip {
            return;
        }
    }
    assert!(checked > 0, "no exact row was checked");
}

#[test]
fn slope_tier_exact_rows() {
    check_rows(false);
}

negative_control!(
    slope_tier_exact_rows,
    "a slope of the opposite sign is off from the central difference by twice its size, so it must fail",
    expected = "off by",
    {
        check_rows(true);
    }
);

/// Each encode row's slope at the decodes as they come, every component, against the central difference: the largest
/// excess over the row's tolerance (negative where every slope agrees). `flip` flips the dual's sign.
fn canon_sites(flip: bool) -> f64 {
    let registry = Registry::standard();
    let mut worst = f64::NEG_INFINITY;
    for name in ["z_α", "z_β", "z_q0", "z_q1", "z_q2", "z_q3", "α", "β"] {
        let row = registry.row(name).unwrap();
        let Some(Slope::Exact(dual)) = row.slope else {
            panic!("{name} is exact")
        };
        let f = row.forward.unwrap();
        for z in PROBES {
            let ic = decode::<Defaults, f64>(&Latent::new(z)).ic;
            let base = flat(&ic);
            for k in 0..15 {
                let slope = dual(&seeded(&ic, k)).d * if flip { -1.0 } else { 1.0 };
                let h = f64::EPSILON.cbrt() * base[k].abs().max(1.0);
                let (mut up, mut down) = (base, base);
                up[k] += h;
                down[k] -= h;
                let difference = (f(&unflat(&up)) - f(&unflat(&down))) / (up[k] - down[k]);
                worst =
                    worst.max((slope - difference).abs() - tolerance(dual, &base, k, h, f(&ic)));
            }
        }
    }
    worst
}

/// The decode puts `I = 1`, the centre of mass at 0 and `ρ_y = 0`: the encode's canonical-form sites, which are
/// bookkeeping shortcuts and not kinks, so the slope there is the smooth one. Criterion, fixed before measuring: every
/// encode row, along every one of the 15 components, within `tolerance(row, h)` of the central difference at
/// `h = ε^{1/3}·max(1, |x|)`, which steps off the sites on both sides. Control: the dual's sign flipped.
#[test]
fn slope_tier_canon_sites() {
    let worst = canon_sites(false);
    assert!(
        worst <= 0.0,
        "a slope at a canonical-form site is off the difference by {worst:e} over its tolerance"
    );
}

negative_control!(
    slope_tier_canon_sites,
    "slopes of the opposite sign are off the difference, so the test must fail",
    expected = "off the difference",
    {
        let worst = canon_sites(true);
        assert!(worst <= 0.0, "a slope at a canonical-form site is off the difference by {worst:e} over its tolerance");
    }
);

/// Per declared row kink, a state whose footprint straddles it: `(row, state)`. The states:
/// an equilateral triangle (every separation ties, the `min/max` switch), a circular pair 0, 1 (`e = 0`, where the
/// `max(·, 0)` under the root is an edge), the pair 0, 1 almost coincident (`ρ ≈ 0`, the pole of the Jacobi ratio and of the third-body plane's `ξ` and `η`), and the
/// third body at the pair's centre of mass (`λ = 0`, the shape sphere's pole, where `θ` and `φ` are undefined).
fn kink_states() -> Vec<(&'static str, Ic<f64>)> {
    let still = [[0.0; 2]; 3];
    let triangle = Ic {
        m: [0.3, 0.3, 0.4],
        r: [[0.0, 0.0], [1.0, 0.0], [0.5, 0.75f64.sqrt()]],
        p: [[0.01, 0.02], [-0.02, 0.01], [0.01, -0.03]],
    };
    let v = (0.6f64).sqrt();
    let circular = Ic {
        m: [0.3, 0.3, 0.4],
        r: [[0.0, 0.0], [1.0, 0.0], [3.0, 1.0]],
        p: [[0.0, -0.3 * 0.5 * v], [0.0, 0.3 * 0.5 * v], [0.0, 0.0]],
    };
    let close = Ic {
        m: [0.3, 0.3, 0.4],
        r: [[0.0, 0.0], [1e-5, 0.0], [0.7, 0.4]],
        p: still,
    };
    let centred = Ic {
        m: [0.3, 0.3, 0.4],
        r: [[-0.5, 0.0], [0.5, 0.0], [0.0, 0.0]],
        p: [[0.0, 0.1], [0.0, -0.1], [0.0, 0.0]],
    };
    vec![
        ("min(r_ij)/max(r_ij)", triangle),
        ("inner eccentricity e (0, 1)", circular),
        ("‖λ‖/‖ρ‖", close),
        ("ξ", close),
        ("η", close),
        ("θ", centred),
        ("φ", centred),
    ]
}

const FOOTPRINT: f64 = 1e-3;

/// A footprint straddling each declared row kink flags it, as the row's one declared kink and (the cause, a jump of the
/// slope or an unbounded slope, is the detector's and is not asserted); the same row with its kink
/// declaration removed does not flag; and a generic probe of each row does not flag.
#[test]
fn slope_tier_row_kinks() {
    let registry = Registry::standard();
    for (name, ic) in kink_states() {
        let row = registry.row(name).unwrap();
        let hit = flag(row, &ic, FOOTPRINT);
        assert!(
            hit.is_some(),
            "{name}: the footprint straddling its kink is not flagged"
        );
        assert_eq!(
            hit.and_then(|h| h.kink),
            Some(row.kinks[0]),
            "{name}: flagged as another kink"
        );
        let bare = Row { kinks: &[], ..*row };
        assert_eq!(
            flag(&bare, &ic, FOOTPRINT),
            None,
            "{name}: flagged with its declaration removed"
        );
        for probe in probes() {
            let far = flag(row, &probe, FOOTPRINT);
            assert_eq!(far, None, "{name}: a generic probe is flagged as {far:?}");
        }
    }
}

negative_control!(
    slope_tier_row_kinks,
    "a row with its declaration removed is not flagged at its kink, so the test must fail",
    expected = "is not flagged",
    {
        let registry = Registry::standard();
        for (name, ic) in kink_states() {
            let bare = Row {
                kinks: &[],
                ..*registry.row(name).unwrap()
            };
            let hit = flag(&bare, &ic, FOOTPRINT);
            assert!(
                hit.is_some(),
                "{name}: the footprint straddling its kink is not flagged"
            );
        }
    }
);

/// The row `min(r_ij)/max(r_ij)` with body 2's `y` at `1 + offset`: bodies 0 and 1 are a unit apart, so the minimum
/// switches between `r₀₁` and `r₀₂` at `offset = 0`, and `r₁₂` is the maximum. That kink lies along component 8
/// (body 2's `y`), at distance `|offset|` from the footprint's centre.
fn tie_at(offset: f64) -> Ic<f64> {
    Ic {
        m: [0.3, 0.3, 0.4],
        r: [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0 + offset]],
        p: [[0.01, 0.02], [-0.02, 0.01], [0.01, -0.03]],
    }
}

/// The centre-based criterion: the largest relative change of the slopes over the 30 points `ic ± h·eⱼ`, at `h` against
/// at `h/2`, a jump where the smaller is at least 0.75 of the larger. It sees only a kink within `h/2` of the centre.
fn centre_criterion(row: &Row, ic: &Ic<f64>, h: f64) -> bool {
    let Some(Slope::Exact(dual)) = row.slope else {
        panic!("{}: no exact slope", row.name);
    };
    let slopes =
        |c: &[f64; 15]| -> [f64; 15] { std::array::from_fn(|k| dual(&seeded(&unflat(c), k)).d) };
    let base = flat(ic);
    let centre = slopes(&base);
    let spread = |h: f64| {
        let mut worst = 0.0f64;
        for j in 0..15 {
            for sign in [-1.0, 1.0] {
                let mut c = base;
                c[j] += sign * h;
                let s = slopes(&c);
                for k in 0..15 {
                    worst = worst.max((s[k] - centre[k]).abs() / centre[k].abs().max(1.0));
                }
            }
        }
        worst
    };
    let wide = spread(h);
    wide > 1e-9 && spread(0.5 * h) >= 0.75 * wide
}

const OFFSETS: [f64; 8] = [0.05, 0.1, 0.25, 0.4, 0.6, 0.7, 0.9, 0.99];

fn tie_offsets(row: &Row, old: bool) {
    for h in [FOOTPRINT, 1e-2] {
        for offset in OFFSETS {
            for sign in [-1.0, 1.0] {
                let ic = tie_at(-sign * offset * h);
                let jump = Hit {
                    cause: Cause::Jump,
                    kink: Some(Kink::OrderSwitch),
                };
                let hit = if old {
                    centre_criterion(row, &ic, h).then_some(jump)
                } else {
                    flag(row, &ic, h)
                };
                assert_eq!(
                    hit,
                    Some(jump),
                    "{}: the tie at {sign}·{offset}·h from the centre, h = {h}, is not flagged",
                    row.name
                );
            }
        }
    }
}

/// The tie of `min(r_ij)/max(r_ij)` flags at every offset from the footprint's centre below `h`, on either side,
/// as a jump of the slope, the row's declared kink. Criterion, written before the run: `Cause::Jump` and
/// `Kink::OrderSwitch` at each of the eight offsets, both signs, at `h` of 1e-3 and 1e-2. The footprint is the axis cross:
/// the tie lies along component 8, so it is within `h` along an axis; a tie surface oblique to every axis can lie within
/// `h` perpendicular and cross no axis within `h`.
#[test]
fn slope_tier_row_kink_anywhere_in_the_footprint() {
    let registry = Registry::standard();
    tie_offsets(registry.row("min(r_ij)/max(r_ij)").unwrap(), false);
}

negative_control!(
    slope_tier_row_kink_anywhere_in_the_footprint,
    "the centre-based criterion misses a tie between h/2 and h from the centre, so the test must fail",
    expected = "0.6·h from the centre",
    {
        let registry = Registry::standard();
        let row = registry.row("min(r_ij)/max(r_ij)").unwrap();
        // Pinned: it sees the tie at 0.4h and loses it at 0.6h.
        assert!(
            centre_criterion(row, &tie_at(-0.4 * FOOTPRINT), FOOTPRINT),
            "the centre-based criterion misses 0.4h"
        );
        tie_offsets(row, true);
    }
);

/// With the kink declaration removed, the same states flag nothing.
#[test]
fn slope_tier_row_kink_needs_the_declaration() {
    let registry = Registry::standard();
    let bare = Row {
        kinks: &[],
        ..*registry.row("min(r_ij)/max(r_ij)").unwrap()
    };
    for offset in OFFSETS {
        let hit = flag(&bare, &tie_at(offset * FOOTPRINT), FOOTPRINT);
        assert_eq!(hit, None, "{offset}·h: flagged with no declaration");
    }
}

negative_control!(
    slope_tier_row_kink_needs_the_declaration,
    "with the declaration removed nothing flags, so asking for a flag must fail",
    expected = "is not flagged",
    {
        let registry = Registry::standard();
        let bare = Row {
            kinks: &[],
            ..*registry.row("min(r_ij)/max(r_ij)").unwrap()
        };
        tie_offsets(&bare, false);
    }
);

/// No exact row that declares a kink flags at its measurement states (`PROBES`; the hierarchy for the overlays that blank
/// off one), at the footprint `FOOTPRINT`: a declared kink is a place, not a region the generic state is in. Criterion,
/// written before the run: `flag` returns `None` at each.
fn rows_clear_of_their_kinks(states: &dyn Fn(&str) -> Vec<Ic<f64>>) {
    let registry = Registry::standard();
    for row in registry.rows() {
        if row.kinks.is_empty() || !matches!(row.slope, Some(Slope::Exact(_))) {
            continue;
        }
        for ic in states(row.name) {
            let hit = flag(row, &ic, FOOTPRINT);
            assert_eq!(
                hit, None,
                "{}: a generic state is flagged as {hit:?}",
                row.name
            );
        }
    }
}

#[test]
fn slope_tier_rows_clear_of_their_kinks() {
    rows_clear_of_their_kinks(&states_of);
}

negative_control!(
    slope_tier_rows_clear_of_their_kinks,
    "the states that straddle a kink are flagged, so the test must fail",
    expected = "a generic state is flagged as",
    {
        let at_kinks = |name: &str| {
            kink_states()
                .into_iter()
                .filter(|(n, _)| *n == name)
                .map(|(_, ic)| ic)
                .collect()
        };
        rows_clear_of_their_kinks(&at_kinks);
    }
);
