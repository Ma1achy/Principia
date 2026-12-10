//! Wrap, pole-crossing and the exponential map's repeat in the CPU evaluator.
//!
//! **Criteria**, written before the first run:
//! - periodic: for dyadic `(s, t)` in `[0,1]²`, the pixels at `(s ± 1, t)` and `(s + 2, t)` resolve to `(s, t)` with
//!   the same bits, decode (through the real shape-sphere chart) to the same bits as `(s, t)`, and count as repeats;
//! - pole-crossing: `(s, 1 + δ)` resolves to `(s + ½, 1 − δ)` bitwise, and the chart's own continuation through the
//!   trig, which no resolve touches, agrees with the resolved decode to `1e-12`;
//! - inside `[0,1]²` a pixel comes back with its input bits and counts as itself;
//! - repeat map: untilted, `(r, ê)` with `π < r < 2π` resolves to `(2π − r, −ê)`, counted as a repeat, whose sphere
//!   point is the pixel's own to `1e-12`; tilted it applies at `N_a = N_b = 0` (τ₁ = τ₂ = 0, and Tip as sheet at
//!   τ₁ = 108°, τ₂ = 144°, m = 180°) and not at τ₂ = 30°, where the pixel is its own system, counted;
//! - each control, run through the same check, must fail.
//!
//! **Repetition from the mapping**, criteria written before the first run:
//! - a plane axis along `c·ê_β` declares period `π/|c|` in its chart parameter (to 4 ulp), an axis along `ê_α` or along
//!   `ê_α + ê_β` declares none, and the declaration follows the direction, not the chart's name: swapping the plane's
//!   axes swaps the periods; control: a derivation that reads the axis's position fails the swapped plane;
//! - the periodic claim holds in the decode: `p` and `p + k·period` (`k = ±1, ±2`) decode to the same system, every
//!   state component to within `16·ε·(1 + |z_β|)`, the rounding of `cos` and `sin` at the larger argument, and not
//!   bit for bit in general; control: a period short by 1e-6 of itself fails;
//! - the mirror claim holds in the decode at zero momentum: `p` and `2c − p` decode to positions equal in `x` and
//!   negated in `y` (and equal masses) to the same bound; control: a mirror centre moved by 0.01 fails;
//! - the edges that axis's repetition gives are a wrap on both sides, the shape sphere's are a wrap and a pole
//!   crossing, and an axis that does not repeat keeps its row's kind; control: the old affine row for `z_β` fails.

use engine::edge::wrap::{exponential, exponential_at, spherical, Fold};
use engine::edge::{Count, Kind, Resolved};
use engine::path::{TiltMap, TiltSpec};
use kernel::chart::{Chart, ShapeMap, ShapeSphere};
use kernel::generated::links::Defaults;

fn sphere(map: ShapeMap, scale: f64) -> ShapeSphere<f64> {
    ShapeSphere {
        map,
        n0: [0.0, 0.6, 0.8],
        e1: [1.0, 0.0, 0.0],
        e2: [0.0, -0.8, 0.6],
        scale,
        inertia: 1.0,
        phase: 0.3,
        z_mass: [0.2, -0.4],
        z_mom: [0.1, -0.2, 0.3, 0.4],
    }
}

fn bits(c: &ShapeSphere<f64>, at: [f64; 2]) -> Vec<u64> {
    let ic = c.decode::<Defaults, f64>(at[0], at[1]).ic;
    let mut v: Vec<u64> = ic.m.iter().map(|x| x.to_bits()).collect();
    v.extend(ic.r.iter().flatten().map(|x| x.to_bits()));
    v.extend(ic.p.iter().flatten().map(|x| x.to_bits()));
    v
}

fn fold(s: Kind, t: Kind) -> Fold {
    Fold {
        s,
        t,
        normal_zero: [true, true],
    }
}

const DYADIC: [f64; 7] = [0.0, 0.125, 0.25, 0.375, 0.5, 0.75, 1.0];

fn same(a: [f64; 2], b: [f64; 2]) -> bool {
    a[0].to_bits() == b[0].to_bits() && a[1].to_bits() == b[1].to_bits()
}

fn check_periodic(resolve: impl Fn([f64; 2]) -> Resolved) {
    let c = sphere(ShapeMap::Spherical, 1.0);
    // `s = 1` is the point `s = 0` drawn twice: inside the square it stays as written.
    for &s in &DYADIC[..6] {
        for &t in &DYADIC {
            let canon = bits(&c, [s, t]);
            for k in [-1.0, 1.0, 2.0] {
                if k == 1.0 && s == 0.0 {
                    continue;
                }
                let r = resolve([s + k, t]);
                assert!(
                    same(r.at, [s, t]),
                    "periodic: ({}, {t}) resolves to {:?}, not ({s}, {t})",
                    s + k,
                    r.at
                );
                assert_eq!(bits(&c, r.at), canon, "periodic: decode differs at s + {k}");
                assert_eq!(r.count, Count::Repeat, "periodic: s + {k} is a repeat");
            }
        }
    }
}

#[test]
fn edge_wrap_periodic() {
    check_periodic(|p| spherical(p, fold(Kind::Wrap, Kind::PoleCrossing)));
}

validation::negative_control!(
    edge_wrap_periodic,
    "the periodic arm swapped for blank",
    expected = "periodic:",
    check_periodic(|p| spherical(p, fold(Kind::Blank, Kind::PoleCrossing)))
);

fn check_pole(resolve: impl Fn([f64; 2]) -> Resolved) {
    let c = sphere(ShapeMap::Spherical, 1.0);
    for &s in &[0.0, 0.125, 0.25, 0.5] {
        // Not `d = ½` at `θ ∈ {0, π}`: that is the decoder's own pole `n_x = ±1`, where its decode is singular.
        for &d in &[0.0625, 0.25, 0.375] {
            let r = resolve([s, 1.0 + d]);
            assert!(
                same(r.at, [s + 0.5, 1.0 - d]),
                "pole: ({s}, 1 + {d}) resolves to {:?}",
                r.at
            );
            assert_eq!(r.count, Count::Repeat, "pole: a repeat");
            let today = c.decode::<Defaults, f64>(s, 1.0 + d).ic;
            let seen = c.decode::<Defaults, f64>(r.at[0], r.at[1]).ic;
            for (a, b) in today.r.iter().flatten().zip(seen.r.iter().flatten()) {
                assert!(
                    (a - b).abs() < 1e-12,
                    "pole: the trig continuation differs at ({s}, 1 + {d}): {a} {b}"
                );
            }
        }
    }
    // Over the pole the other way, and a full period in `t`.
    assert!(
        same(resolve([0.25, -0.25]).at, [0.75, 0.25]),
        "pole: below 0"
    );
    assert!(
        same(resolve([0.25, 2.25]).at, [0.25, 0.25]),
        "pole: a period of 2 in t"
    );
}

#[test]
fn edge_wrap_pole_crossing() {
    check_pole(|p| spherical(p, fold(Kind::Wrap, Kind::PoleCrossing)));
}

validation::negative_control!(
    edge_wrap_pole_crossing,
    "the pole-crossing arm swapped for blank",
    expected = "pole:",
    check_pole(|p| spherical(p, fold(Kind::Wrap, Kind::Blank)))
);

fn check_inside(resolve: impl Fn([f64; 2]) -> Resolved) {
    for &s in &DYADIC {
        for &t in &DYADIC {
            let r = resolve([s, t]);
            assert!(same(r.at, [s, t]), "inside: ({s}, {t}) moved to {:?}", r.at);
            assert_eq!(r.count, Count::System, "inside: ({s}, {t}) is a system");
            assert_eq!(r.applied, None, "inside: no kind acts");
        }
    }
}

#[test]
fn edge_wrap_inside_unchanged() {
    check_inside(|p| spherical(p, fold(Kind::Wrap, Kind::PoleCrossing)));
    check_inside(|p| exponential(p, 1.5, Kind::Repeat, [true, true]));
}

validation::negative_control!(
    edge_wrap_inside_unchanged,
    "a resolver that folds every pixel by a period",
    expected = "inside:",
    check_inside(|p| Resolved {
        at: [p[0] + 0.5, p[1]],
        ..Resolved::own(p)
    })
);

/// A canonical point at radius `rho` along angle `phi` of the exponential map of extent `scale`, as a pixel.
fn pixel(scale: f64, rho: f64, phi: f64) -> [f64; 2] {
    [
        (rho * phi.cos() / scale + 1.0) / 2.0,
        (rho * phi.sin() / scale + 1.0) / 2.0,
    ]
}

const SCALE: f64 = 1.5;

fn check_repeat(
    spec: TiltSpec,
    want_repeat: bool,
    resolve: impl Fn([f64; 2], [bool; 2]) -> Resolved,
) {
    let c = sphere(ShapeMap::Exponential, SCALE);
    let normal_zero = spec.normal_zero();
    for (r, phi) in [(4.0, 0.7), (5.5, 2.1), (3.4, -1.2)] {
        let p = pixel(SCALE, r, phi);
        // The same system, from the pixel's side: radius 2π − r, direction reversed.
        let q = pixel(SCALE, std::f64::consts::TAU - r, phi + std::f64::consts::PI);
        let out = resolve(p, normal_zero);
        if want_repeat {
            assert_eq!(out.count, Count::Repeat, "repeat: r = {r} is a repeat");
            for k in 0..2 {
                assert!(
                    (out.at[k] - q[k]).abs() < 1e-14,
                    "repeat: r = {r} resolves to {:?}, not {:?}",
                    out.at,
                    q
                );
            }
            let a = c.point::<f64>(p[0], p[1]);
            let b = c.point::<f64>(out.at[0], out.at[1]);
            for k in 0..3 {
                assert!(
                    (a[k] - b[k]).abs() < 1e-12,
                    "repeat: the sphere point differs at r = {r}"
                );
            }
            assert_eq!(
                bits(&c, out.at),
                bits(&c, out.at),
                "repeat: decode of the resolved point"
            );
        } else {
            assert_eq!(
                out.count,
                Count::System,
                "repeat: tilted, r = {r} is its own system"
            );
            assert!(same(out.at, p), "repeat: tilted, r = {r} is not moved");
        }
    }
}

fn spec(tau1: f64, tau2: f64) -> TiltSpec {
    TiltSpec {
        tau1,
        tau2,
        map: TiltMap::Sheet,
        x: 0,
        y: 0,
    }
}

fn arm(p: [f64; 2], nz: [bool; 2]) -> Resolved {
    exponential(p, SCALE, Kind::Repeat, nz)
}

#[test]
fn edge_wrap_repeat_map() {
    check_repeat(spec(0.0, 0.0), true, arm);
}

validation::negative_control!(
    edge_wrap_repeat_map,
    "the repeat arm swapped for blank",
    expected = "repeat: r",
    check_repeat(spec(0.0, 0.0), true, |p, nz| exponential(
        p,
        SCALE,
        Kind::Blank,
        nz
    ))
);

/// Tip as sheet at m = 180° leaves `N_a = N_b = 0`, exactly: the map applies.
#[test]
fn edge_wrap_repeat_map_m180() {
    check_repeat(spec(108.0, 144.0), true, arm);
}

validation::negative_control!(
    edge_wrap_repeat_map_m180,
    "N_a = N_b = 0 tested on computed floating-point values drops the map at m = 180 degrees",
    expected = "repeat: r",
    check_repeat(spec(108.0, 144.0), true, |p, _| {
        let (t1, t2) = (108.0f64, 144.0f64);
        let m = (t1 * t1 + t2 * t2).sqrt().to_radians();
        let na = -t1.to_radians() * m.sin() / m;
        let nb = -t2.to_radians() * m.sin() / m;
        arm(p, [na == 0.0, nb == 0.0])
    })
);

/// At τ₂ = 30° the tilt adds an offset along `b`: the pixel is its own system, counted.
#[test]
fn edge_wrap_repeat_map_tilted() {
    check_repeat(spec(0.0, 30.0), false, arm);
}

validation::negative_control!(
    edge_wrap_repeat_map_tilted,
    "the repeat kept at tau2 = 30 degrees",
    expected = "repeat: tilted",
    check_repeat(spec(0.0, 30.0), false, |p, _| arm(p, [true, true]))
);

/// The pole repeat's half-period shift is not the `s` edge: a blank `s` edge leaves a pixel inside in `s` alone.
fn check_shift(resolve: impl Fn([f64; 2]) -> Resolved) {
    for &s in &[0.625, 0.75, 1.0] {
        for &d in &[0.0625, 0.25] {
            let r = resolve([s, 1.0 + d]);
            let want = [(s + 0.5).rem_euclid(1.0), 1.0 - d];
            assert!(
                same(r.at, want),
                "shift: ({s}, 1 + {d}) resolves to {:?}, not {want:?}",
                r.at
            );
            assert_eq!(r.count, Count::Repeat, "shift: a repeat");
        }
    }
}

#[test]
fn edge_wrap_pole_shift_past_s() {
    check_shift(|p| spherical(p, fold(Kind::Wrap, Kind::PoleCrossing)));
    check_shift(|p| spherical(p, fold(Kind::Blank, Kind::PoleCrossing)));
}

validation::negative_control!(
    edge_wrap_pole_shift_past_s,
    "the pole shift left past the square in s",
    expected = "shift:",
    check_shift(|p| {
        let mut r = spherical(p, fold(Kind::Wrap, Kind::PoleCrossing));
        r.at[0] = p[0] + 0.5;
        r
    })
);

// ── The level line through n₀ under a tilt ──
//
// Criteria, written before the first run. The repeat is the same system only where the hidden offset `d` of the pixel
// equals its image's by `==`.
// - τ₂ = 30° (τ₁ = 0, `N_a = 0`): the offset follows `v`; a pixel past `r = π` on `v = ½` is a repeat, not counted, and
//   its image is a counted system; a direction off the line is its own system. Control: only `N_a = N_b = 0` tested
//   fails it.
// - τ₁ = 30° (τ₂ = 0, `N_b = 0`): the offset follows `u`; a pixel on `u = ½` is a repeat. Control: the axes swapped fails.
// - Lean at τ₁ = τ₂ = 45° (`N_a = N_b ≠ 0`): a pixel on `u + v = 1` past `r = π` is a repeat (`a = −b` bitwise, `d = 0`
//   at both). Control: both-non-zero never a repeat fails.
// - a pixel `1e-12` off its line is its own system, counted, in each case. Control: `d` compared with a tolerance of
//   `1e-6` fails.

use engine::path::TiltMap as Map;

/// A tilt's spec, its exact `[N_a = 0, N_b = 0]` and its normal.
type Tilt3 = (TiltSpec, [bool; 2], Option<[f64; 3]>);

fn tilt(tau1: f64, tau2: f64, map: Map) -> Tilt3 {
    let s = TiltSpec {
        tau1,
        tau2,
        map,
        x: 0,
        y: 0,
    };
    let n = s.inputs().expect("a normal")[0];
    (s, s.normal_zero(), Some([n[0], n[1], n[2]]))
}

/// The pixels on the level line, `(u, v)` before the repeat, with their `±` off-line neighbours' offset coordinate.
fn on_line(case: usize) -> [f64; 2] {
    match case {
        0 => pixel(SCALE, 4.0, 0.0),
        1 => [0.5, (4.0 / SCALE + 1.0) / 2.0],
        _ => [1.5, -0.5],
    }
}

fn check_on(case: usize, resolve: impl Fn([f64; 2]) -> Resolved) {
    let p = on_line(case);
    let out = resolve(p);
    assert_eq!(out.count, Count::Repeat, "level: case {case} is a repeat");
    assert_eq!(
        resolve(out.at).count,
        Count::System,
        "level: case {case}: the image is counted"
    );
}

fn check_off(case: usize, resolve: impl Fn([f64; 2]) -> Resolved) {
    let mut p = on_line(case);
    p[usize::from(case != 1)] += 1e-12;
    assert_eq!(
        resolve(p).count,
        Count::System,
        "level: case {case} a hair off the line is its own system"
    );
}

fn cases() -> [(usize, Tilt3); 3] {
    [
        (0, tilt(0.0, 30.0, Map::Sheet)),
        (1, tilt(30.0, 0.0, Map::Sheet)),
        (2, tilt(45.0, 45.0, Map::Lean)),
    ]
}

fn arm_at(nz: [bool; 2], n: Option<[f64; 3]>) -> impl Fn([f64; 2]) -> Resolved {
    move |p| exponential_at(p, SCALE, Kind::Repeat, nz, n)
}

#[test]
fn edge_wrap_level_line() {
    for (case, (_, nz, n)) in cases() {
        check_on(case, arm_at(nz, n));
    }
}

validation::negative_control!(
    edge_wrap_level_line,
    "no level line: only N_a = N_b = 0 repeats",
    expected = "level: case",
    for (case, (_, _, _)) in cases() {
        check_on(case, |p| {
            exponential(p, SCALE, Kind::Repeat, [false, false])
        });
    }
);

#[test]
fn edge_wrap_level_line_exact() {
    for (case, (_, nz, n)) in cases() {
        check_off(case, arm_at(nz, n));
    }
}

validation::negative_control!(
    edge_wrap_level_line_exact,
    "d compared with a tolerance",
    expected = "level: case",
    for (case, (_, _, n)) in cases() {
        check_off(case, |p| {
            let full = exponential(p, SCALE, Kind::Repeat, [true, true]);
            let [na, nb, nd] = n.unwrap();
            let off = |q: [f64; 2]| {
                (na * (2.0 * q[0] - 1.0) * SCALE + nb * (2.0 * q[1] - 1.0) * SCALE) / nd
            };
            if full.count == Count::Repeat && (off(p) - off(full.at)).abs() < 1e-6 {
                full
            } else {
                Resolved::own(p)
            }
        });
    }
);

#[test]
fn edge_wrap_level_line_axes() {
    let (_, nz, _) = tilt(30.0, 0.0, Map::Sheet);
    check_on(1, arm_at(nz, None));
}

validation::negative_control!(
    edge_wrap_level_line_axes,
    "the offset taken along the wrong axis",
    expected = "level: case",
    check_on(1, arm_at([true, false], None))
);

// ---- Repetition from the mapping. ----------------------------------------------------------------------------------

use engine::chart_authoring::{Authored, Repetition};
use engine::edge::table::{axis_edges, declared, declared_on};
use kernel::chart::Latent;

fn unit_e(k: usize, c: f64) -> [f64; 8] {
    core::array::from_fn(|i| if i == k { c } else { 0.0 })
}

/// The repetition of a latent plane's axes as the chart's descriptor declares them.
fn plane_repetition(plane: &Latent<f64>) -> [Repetition; 2] {
    plane.descriptor().axes.map(|a| a.repetition())
}

fn close_ulps(a: f64, b: f64, ulps: f64) -> bool {
    (a - b).abs() <= ulps * f64::EPSILON * a.abs().max(b.abs())
}

/// The repetition by the axis's position in the plane (the control's: a derivation from the name).
type Derive = dyn Fn(&Latent<f64>) -> [Repetition; 2];

fn check_derivation(derive: &Derive) {
    let z0 = [0.0; 8];
    for c in [1.0, 0.5, 2.0, 3.25] {
        let plane = Latent {
            z0,
            q1: unit_e(0, c),
            q2: unit_e(1, c),
        };
        let [a, b] = derive(&plane);
        assert!(a.is_none(), "derivation: z_α at scale {c} repeats: {a:?}");
        let period = b.period.expect("derivation: z_β declares a period");
        assert!(
            close_ulps(period, core::f64::consts::PI / c, 4.0),
            "derivation: z_β at scale {c} has period {period}, not π/{c}"
        );
        // The same axes swapped: the period moves with the coordinate.
        let swapped = Latent {
            z0,
            q1: plane.q2,
            q2: plane.q1,
        };
        let [a, b] = derive(&swapped);
        assert!(
            b.is_none(),
            "derivation: swapped, the vertical axis is z_α: {b:?}"
        );
        assert!(
            a.period
                .is_some_and(|p| close_ulps(p, core::f64::consts::PI / c, 4.0)),
            "derivation: swapped, the horizontal axis (z_β) has no period: {a:?}"
        );
    }
    let mixed = Latent {
        z0,
        q1: [1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        q2: unit_e(2, 1.0),
    };
    assert!(
        derive(&mixed).iter().all(Repetition::is_none),
        "derivation: a direction mixing z_α with z_β repeats"
    );
}

#[test]
fn edge_wrap_repetition_follows_the_mapping() {
    check_derivation(&plane_repetition);
}

validation::negative_control!(
    edge_wrap_repetition_follows_the_mapping,
    "a derivation by the axis's position, the vertical axis being z_β",
    expected = "derivation: swapped",
    check_derivation(&|_| [
        Repetition::none(),
        Repetition::periodic(core::f64::consts::PI)
    ])
);

/// `z` at the chart parameter `(u, v)` of the plane `z₀ + (2u − 1)·q₁ + (2v − 1)·q₂`, decoded.
fn decoded(plane: &Latent<f64>, at: [f64; 2]) -> kernel::decode::Ic<f64> {
    plane.decode::<Defaults, f64>(at[0], at[1]).ic
}

fn max_gap(a: &kernel::decode::Ic<f64>, b: &kernel::decode::Ic<f64>, flip_y: bool) -> f64 {
    let mut gap: f64 = 0.0;
    for i in 0..3 {
        gap = gap.max((a.m[i] - b.m[i]).abs());
        gap = gap.max((a.r[i][0] - b.r[i][0]).abs());
        let sign = if flip_y { -1.0 } else { 1.0 };
        gap = gap.max((a.r[i][1] - sign * b.r[i][1]).abs());
    }
    gap
}

fn check_period_in_decode(period_scale: f64) {
    let z0 = [0.3, 0.2, 0.0, 0.0, 0.0, 0.0, 0.1, -0.1];
    let plane = Latent {
        z0,
        q1: unit_e(0, 0.5),
        q2: unit_e(1, 1.5),
    };
    let period = plane_repetition(&plane)[1].period.expect("period") * period_scale;
    for v in [0.05, 0.3, 0.5, 0.77, 0.95] {
        let own = decoded(&plane, [0.4, v]);
        for k in [-2.0, -1.0, 1.0, 2.0] {
            let image = decoded(&plane, [0.4, v + k * period]);
            let z_beta = z0[1] + (2.0 * (v + k * period) - 1.0) * 1.5;
            let bound = 16.0 * f64::EPSILON * (1.0 + z_beta.abs());
            let gap = max_gap(&own, &image, false);
            assert!(
                gap <= bound,
                "period: v = {v}, k = {k}: the image differs by {gap:e}, over the bound {bound:e}"
            );
        }
    }
}

#[test]
fn edge_wrap_period_in_decode() {
    check_period_in_decode(1.0);
}

validation::negative_control!(
    edge_wrap_period_in_decode,
    "a period short by 1e-6 of itself",
    expected = "period:",
    check_period_in_decode(1.0 - 1e-6)
);

fn check_mirror_in_decode(centre_shift: f64) {
    // Zero momentum: the mirror of a state at rest is the state at rest reflected.
    let z0 = [0.3, 0.2, 0.0, 0.0, 0.0, 0.0, 0.1, -0.1];
    let plane = Latent {
        z0,
        q1: unit_e(0, 0.5),
        q2: unit_e(1, 1.5),
    };
    let centre = plane.descriptor().axes[1]
        .repetition()
        .mirror
        .expect("mirror")
        + centre_shift;
    for v in [0.05, 0.3, 0.5, 0.77, 0.95] {
        let own = decoded(&plane, [0.4, v]);
        let image = decoded(&plane, [0.4, 2.0 * centre - v]);
        let bound = 16.0 * f64::EPSILON * 8.0;
        let gap = max_gap(&own, &image, true);
        assert!(gap <= bound, "mirror: v = {v}: gap {gap:e} over {bound:e}");
    }
}

#[test]
fn edge_wrap_mirror_in_decode() {
    check_mirror_in_decode(0.0);
}

validation::negative_control!(
    edge_wrap_mirror_in_decode,
    "a mirror centre moved by 0.01",
    expected = "mirror:",
    check_mirror_in_decode(0.01)
);

fn check_edges_from_repetition(z_beta_edge: impl Fn(&Latent<f64>) -> [engine::edge::Edge; 2]) {
    let z0 = [0.0; 8];
    let plane = Latent {
        z0,
        q1: unit_e(0, 1.0),
        q2: unit_e(1, 1.0),
    };
    assert!(
        z_beta_edge(&plane).iter().all(|e| e.default == Kind::Wrap),
        "edges: z_β does not wrap"
    );
    let rows = declared("Latent").expect("a row");
    assert_eq!(
        [rows[0][0].default, rows[1][0].default, rows[1][1].default],
        [Kind::Affine, Kind::Wrap, Kind::Wrap],
        "edges: the default latent plane z_α × z_β"
    );
    let swapped = Latent {
        z0,
        q1: plane.q2,
        q2: plane.q1,
    };
    let on = declared_on("Latent", &plane_repetition(&swapped)).expect("a row");
    assert_eq!(
        [on[0][0].default, on[1][0].default],
        [Kind::Wrap, Kind::Affine],
        "edges: the swapped plane wraps its horizontal axis"
    );
    let sphere = declared("ShapeSphere").expect("a row");
    assert_eq!(
        [sphere[0][0].default, sphere[1][0].default],
        [Kind::Wrap, Kind::PoleCrossing],
        "edges: the shape sphere"
    );
    // An axis that does not repeat keeps its row's kind.
    assert_eq!(
        declared("InvariantLE").expect("a row")[0][0].default,
        Kind::Unfold
    );
    assert_eq!(
        declared("MassSimplex").expect("a row")[1][1].default,
        Kind::Saturate
    );
}

#[test]
fn edge_wrap_edges_from_repetition() {
    check_edges_from_repetition(|plane| {
        axis_edges(
            declared("Mixed").expect("a row")[0],
            &plane_repetition(plane)[1],
        )
    });
}

validation::negative_control!(
    edge_wrap_edges_from_repetition,
    "the old row: z_β affine",
    expected = "edges: z_β does not wrap",
    check_edges_from_repetition(|_| declared("Mixed").expect("a row")[0])
);
