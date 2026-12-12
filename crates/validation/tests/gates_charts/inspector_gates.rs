//! The Inspector's gates, `inspector-handles` and `inspector-roundtrip` (TASK-M2-27, TASK-M2-50; REQ-VAL-021,
//! REQ-VAL-022, REQ-VAL-121, REQ-VAL-193, PIT-3): the draws, the handles, the leaks and what they localise, the exact
//! CoM, the verdict at and past its bound, the shape checks and their controls, the Randomise arm, the refusals, and
//! the runner on both gates' fixtures, where every control fails.

use std::path::{Path, PathBuf};

use kernel::decode::Ic;
use kernel::encode::encode;
use kernel::generated::links::Defaults;
use validation::decode_f32_eps::SplitMix;
use validation::eps_phys::EncodeKind;
use validation::gate::{self, ArmBound, Gate, GateConfig, Population, Verdict};
use validation::gauge::Gauge;
use validation::inspector::{
    arm_verdict, ball, below, com, encode_leaky, handle_gaps, handle_samples, inside, latents,
    population_worst, radius_refusal, randomise_ic, randomise_moves, randomise_seed,
    randomise_worst, round_trip, shape_families, verdict, worst, z_gap, Handle, HandlesInput,
    InspectorHandlesGate, InspectorRoundtripGate, Leak, PoleControl, RandomiseArm, RandomiseSeed,
    RoundtripInput, ShapeBounds, ShapeControls, Shapes, COLLINEAR_TOL, COM_BOUND, EQUATOR_BOUND,
    HANDLES, MOVES, POLE_BOUND, ROUNDTRIP,
};
use validation::negative_control;

/// This workspace's root.
fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn handles_input(ics: u32, leak: Leak) -> HandlesInput {
    HandlesInput {
        description: "a test input".to_owned(),
        seed: 3,
        ics,
        radius: 4.0,
        span: 1.0,
        octaves: 4.0,
        leak,
        randomise: None,
    }
}

fn roundtrip_input(samples: u32, encode: EncodeKind, shift: f64) -> RoundtripInput {
    RoundtripInput {
        description: "a test input".to_owned(),
        seed: 3,
        samples,
        radius: 4.0,
        encode,
        shift,
        shapes: 0,
        off_line: 0,
        beta_nudge: false,
        bounds: ShapeBounds::Proposed,
        pole: PoleControl::Own,
        beta_clamp: false,
    }
}

/// The families with no control.
fn plain(n: u32) -> Shapes {
    shape_families(5, n, ShapeControls::default())
}

fn config(name: &str) -> GateConfig {
    gate::config(&root(), name).expect("the gate's gate.json")
}

// ── The draws ────────────────────────────────────────────────────────────────────────────────────────────────────

/// Every draw lies in the ball, and the draws reach across it: some component past `0.8·radius` in magnitude, some
/// vector past `0.8·radius` in norm.
fn check_ball(draw: fn(&mut SplitMix, f64) -> [f64; 8]) {
    let mut rng = SplitMix::new(7);
    let z: Vec<[f64; 8]> = (0..4000).map(|_| draw(&mut rng, 4.0)).collect();
    let norm = |v: &[f64; 8]| v.iter().map(|x| x * x).sum::<f64>().sqrt();
    assert!(z.iter().all(|v| norm(v) < 4.0), "a draw outside the ball");
    assert!(
        z.iter().any(|v| norm(v) > 3.2) && z.iter().flatten().any(|x| x.abs() > 3.2),
        "the draws do not reach across the ball"
    );
}

#[test]
fn inspector_ball() {
    check_ball(ball);
}

negative_control!(
    inspector_ball,
    "draws from the whole cube must fail",
    expected = "a draw outside the ball",
    check_ball(|rng, r| std::array::from_fn(|_| validation::gauge::uniform(rng, -r, r)))
);

/// `handle_samples` gives `ics` ICs, the same from one seed and others from another; each handle moves only its own
/// component of the gauge element, at a size in proportion to the IC's own scale, reaching both ends of its range.
fn check_handles(draw: fn(Handle, &mut SplitMix, f64) -> Gauge) {
    let mut rng = SplitMix::new(11);
    let id = Gauge::identity();
    for s0 in [1.0 / 16.0, 1.0, 16.0] {
        for _ in 0..200 {
            let g = draw(Handle::Translate, &mut rng, s0);
            assert!(
                g.a.iter().all(|a| a.abs() < s0) && Gauge { a: id.a, ..g } == id,
                "translate-all's offset out of proportion to the state, or another component moved: {g:?}"
            );
            let g = draw(Handle::Boost, &mut rng, s0);
            assert!(
                g.u.iter().all(|u| u.abs() < 1.0 / s0.sqrt()) && Gauge { u: id.u, ..g } == id,
                "boost-all's velocity out of proportion to the state, or another component moved: {g:?}"
            );
            let g = draw(Handle::Rotate, &mut rng, s0);
            assert!(
                g.theta.abs() <= std::f64::consts::PI && Gauge { theta: 0.0, ..g } == id,
                "rotate-all's turn out of range, or another component moved: {g:?}"
            );
            let g = draw(Handle::Scale, &mut rng, s0);
            assert!(
                g.s.log2().abs() <= 4.0 && Gauge { s: 1.0, ..g } == id,
                "scale-all's factor out of range, or another component moved: {g:?}"
            );
        }
    }
    let spread = |h: Handle, pick: fn(&Gauge) -> f64, lo: f64| {
        let mut rng = SplitMix::new(13);
        let v: Vec<f64> = (0..400).map(|_| pick(&draw(h, &mut rng, 1.0))).collect();
        v.iter().any(|&x| x > lo) && v.iter().any(|&x| x < -lo)
    };
    assert!(
        spread(Handle::Translate, |g| g.a[0], 0.8)
            && spread(Handle::Translate, |g| g.a[1], 0.8)
            && spread(Handle::Boost, |g| g.u[0], 0.8)
            && spread(Handle::Boost, |g| g.u[1], 0.8)
            && spread(Handle::Rotate, |g| g.theta, 2.5)
            && spread(Handle::Scale, |g| g.s.log2(), 3.2),
        "the handles' sizes do not reach across their ranges"
    );
}

#[test]
fn inspector_handles_draw() {
    check_handles(|h, rng, s0| h.draw(rng, s0, 1.0, 4.0));
    let i = handles_input(64, Leak::None);
    let list = handle_samples(&i);
    assert_eq!(list.len(), 64, "the IC count");
    assert_eq!(list, handle_samples(&i), "one seed, one list");
    assert_ne!(
        list,
        handle_samples(&HandlesInput { seed: 4, ..i }),
        "another seed draws another list"
    );
    assert!(
        list.iter()
            .all(|s| (s.ic.m.iter().sum::<f64>() - 1.0).abs() < 1e-15),
        "an IC's masses do not sum to 1"
    );
}

/// Each IC is `g₀·D(z)` with `g₀`'s offset and boost in proportion to its scale `s₀ = √I_in` (`D(z)` is at `I = 1`):
/// the CoM within `span·s₀` and the total momentum within `span·s₀^{−1/2}` on each axis, each reaching both ends, and
/// `s₀` reaching both ends of `2^[−octaves, octaves)`.
fn check_ics(list: &[validation::inspector::HandleSample], span: f64, octaves: f64) {
    let mut seen = Vec::new();
    for s in list {
        let x = s.ic;
        let c = kernel::canon::centre_of_mass(x.m, x.r);
        let centred = x.r.map(|v| [v[0] - c[0], v[1] - c[1]]);
        let s0 = kernel::canon::inertia(x.m, centred).sqrt();
        let total = [0, 1].map(|k| x.p.iter().map(|p| p[k]).sum::<f64>());
        let (a, u) = (c.map(|w| w / s0), total.map(|w| w * s0.sqrt()));
        let slack = span * (1.0 + 1e-9);
        assert!(
            a.iter().all(|w| w.abs() <= slack),
            "the IC's offset out of proportion: {a:?}"
        );
        assert!(
            u.iter().all(|w| w.abs() <= slack),
            "the IC's boost out of proportion: {u:?}"
        );
        assert!(
            s0.log2().abs() <= octaves * (1.0 + 1e-9),
            "the IC's scale {s0} out of range"
        );
        seen.push([a[0], a[1], u[0], u[1], s0.log2() * span / octaves]);
    }
    for k in 0..5 {
        assert!(
            seen.iter().any(|v| v[k] > 0.8 * span) && seen.iter().any(|v| v[k] < -0.8 * span),
            "the ICs' gauge does not reach across its range (component {k})"
        );
    }
}

#[test]
fn inspector_handles_ics() {
    check_ics(&handle_samples(&handles_input(400, Leak::None)), 1.0, 4.0);
}

negative_control!(
    inspector_handles_ics,
    "ICs boosted past their own scale must fail",
    expected = "the IC's boost out of proportion",
    {
        let mut list = handle_samples(&handles_input(400, Leak::None));
        for s in &mut list {
            s.ic = Gauge {
                u: [5.0, 0.0],
                ..Gauge::identity()
            }
            .act(&s.ic);
        }
        check_ics(&list, 1.0, 4.0)
    }
);

negative_control!(
    inspector_handles_draw,
    "an offset that ignores the state's scale must fail",
    expected = "translate-all's offset out of proportion",
    check_handles(|h, rng, s0| match h {
        Handle::Translate => h.draw(rng, 1.0, 1.0, 4.0),
        _ => h.draw(rng, s0, 1.0, 4.0),
    })
);

#[test]
fn inspector_handle_words() {
    let words: Vec<&str> = Handle::ALL.iter().map(|h| h.word()).collect();
    assert_eq!(
        words,
        ["translate-all", "boost-all", "rotate-all", "scale-all"],
        "the handles' names and order"
    );
}

negative_control!(
    inspector_handle_words,
    "a reversed order must fail",
    expected = "the handles' names and order",
    {
        let words: Vec<&str> = Handle::ALL.iter().rev().map(|h| h.word()).collect();
        assert_eq!(
            words,
            ["translate-all", "boost-all", "rotate-all", "scale-all"],
            "the handles' names and order"
        );
    }
);

// ── The norm and the worst ───────────────────────────────────────────────────────────────────────────────────────

/// `z_gap` is the Euclidean norm of the difference, `z_β`'s on the circle (R-898): `‖(3, 0, 4, 0, …)‖ = 5`, 0 on
/// equal vectors, and `z_β` and `z_β + 2π` one point, `0.1` and `2π − 0.1` 0.2 apart.
fn check_gap(gap: fn([f64; 8], [f64; 8]) -> f64) {
    let a = [1.0, 0.5, 2.0, 0.0, 0.0, 0.0, 0.0, -1.0];
    let b = [4.0, 0.5, 6.0, 0.0, 0.0, 0.0, 0.0, -1.0];
    assert_eq!(gap(a, b), 5.0, "‖(3, 0, 4, 0, …)‖ is not 5");
    assert_eq!(gap(a, a), 0.0, "a vector's gap to itself");
    let tau = std::f64::consts::TAU;
    let at = |beta: f64| [0.0, beta, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
    let wrapped = gap(at(0.1), at(0.1 + tau));
    assert!(wrapped <= 1e-15, "z_β and z_β + 2π are {wrapped} apart");
    let across = gap(at(0.1), at(tau - 0.1));
    assert!(
        (across - 0.2).abs() <= 1e-15,
        "0.1 and 2π − 0.1 are {across} apart, not 0.2"
    );
}

#[test]
fn inspector_z_gap() {
    check_gap(z_gap);
}

negative_control!(
    inspector_z_gap,
    "the max-abs norm must fail",
    expected = "is not 5",
    check_gap(|a, b| a
        .iter()
        .zip(b)
        .map(|(x, y)| (x - y).abs())
        .fold(0.0, f64::max))
);

mod gap_on_the_line {
    use super::*;
    negative_control!(
        inspector_z_gap,
        "the Euclidean norm on ℝ⁸, z_β's difference on the line, must fail",
        expected = "z_β and z_β + 2π are",
        check_gap(|a, b| a
            .iter()
            .zip(b)
            .map(|(x, y)| (x - y) * (x - y))
            .sum::<f64>()
            .sqrt())
    );
}

/// `worst` is the largest value and its first index; a NaN anywhere gives NaN at its index; an empty list `(0, 0)`.
fn check_worst(pick: fn(&[f64]) -> (f64, usize)) {
    assert_eq!(pick(&[1.0, 3.0, 2.0, 3.0]), (3.0, 1), "the first of equals");
    assert_eq!(pick(&[]), (0.0, 0), "an empty list");
    let (w, at) = pick(&[1.0, f64::NAN, 5.0]);
    assert!(w.is_nan() && at == 1, "a NaN dropped: {w} at {at}");
}

#[test]
fn inspector_worst() {
    check_worst(worst);
}

negative_control!(
    inspector_worst,
    "a fold that drops NaN must fail",
    expected = "a NaN dropped",
    check_worst(|v| {
        let w = v.iter().copied().fold(0.0, f64::max);
        (w, v.iter().position(|&x| x == w).unwrap_or(0))
    })
);

/// The verdict passes at the bound itself and fails one ulp past it, and on NaN.
fn check_verdict(judge: fn(f64, f64) -> Verdict) {
    let b = 1.6e-14;
    assert_eq!(judge(b, b), Verdict::Pass, "at the bound");
    assert_eq!(judge(0.0, b), Verdict::Pass, "at 0");
    assert_eq!(
        judge(f64::from_bits(b.to_bits() + 1), b),
        Verdict::Fail,
        "one ulp past the bound"
    );
    assert_eq!(judge(f64::NAN, b), Verdict::Fail, "a NaN");
}

#[test]
fn inspector_verdict() {
    check_verdict(verdict);
}

negative_control!(
    inspector_verdict,
    "a strict verdict must fail at the bound",
    expected = "at the bound",
    check_verdict(|w, b| if w < b { Verdict::Pass } else { Verdict::Fail })
);

// ── The leaks ────────────────────────────────────────────────────────────────────────────────────────────────────

/// With `leak`'s step dropped, `own` moves `z` by order 1 on the typical IC and every other handle only by rounding:
/// the first handle that nudges `z` localises the leak. With no leak, `encode_leaky` is `E` itself, bit for bit.
fn check_localises(leak: Leak, own: Handle) {
    let gaps: Vec<[f64; 4]> = handle_samples(&handles_input(200, leak))
        .iter()
        .map(|s| handle_gaps(s, leak))
        .collect();
    for (k, h) in Handle::ALL.iter().enumerate() {
        let mut v: Vec<f64> = gaps.iter().map(|g| g[k]).collect();
        v.sort_by(f64::total_cmp);
        let median = v[v.len() / 2];
        if *h == own {
            assert!(
                median > 0.1,
                "{leak:?}: its own {} does not move z (median {median:e})",
                h.word()
            );
        } else {
            assert!(
                median < 1e-14,
                "{leak:?}: {} moves z (median {median:e})",
                h.word()
            );
        }
    }
}

#[test]
fn inspector_leaks_localise() {
    check_localises(Leak::Com, Handle::Translate);
    check_localises(Leak::Boost, Handle::Boost);
    check_localises(Leak::Rotate, Handle::Rotate);
    check_localises(Leak::Scale, Handle::Scale);
    for s in handle_samples(&handles_input(64, Leak::None)) {
        assert_eq!(
            encode_leaky(&s.ic, Leak::None),
            encode::<Defaults, f64>(&s.ic).z.z,
            "no leak is not E"
        );
    }
}

negative_control!(
    inspector_leaks_localise,
    "a leak paired with another step's handle must fail",
    expected = "its own translate-all does not move z",
    check_localises(Leak::Boost, Handle::Translate)
);

/// The block inverses of `x` under the defaults.
fn blocks(x: &Ic<f64>) -> [f64; 8] {
    kernel::encode::blocks::invert::<Defaults, f64>(x).z
}

/// `x` with every momentum scaled by `k`.
fn momenta_times(x: &Ic<f64>, k: f64) -> Ic<f64> {
    Ic {
        p: x.p.map(|v| v.map(|w| w * k)),
        ..*x
    }
}

/// Each leak's state, known from a canonical `x = D(z)` moved by a gauge element `g` that `C` undoes: the CoM leak is
/// `x` with its momenta by `(I₀/I_in)^{1/4}`, `I₀ = s² + ‖a‖²` about the origin and `I_in = s²`; the boost leak `x`
/// boosted by the `u` that `g` carries into its own frame; the rotation leak `R(θ)·x`; the scale leak `x` with its
/// momenta by `s^{−1/2}`. Each within `10⁻¹⁰` of `encode`'s, over turns and scales, no mirror: `C` has no mirror step
/// (R-865). *Was:* over turns, parities and scales.
fn check_leak_states(leaky: fn(&Ic<f64>, Leak) -> [f64; 8]) {
    let mut rng = SplitMix::new(19);
    let near = |a: [f64; 8], b: [f64; 8], what: &str| {
        let d = z_gap(a, b);
        assert!(d <= 1e-10, "the {what} leak's state is off by {d:e}");
    };
    for _ in 0..200 {
        let x = validation::inspector::decode_z(ball(&mut rng, 1.5));
        let theta = validation::gauge::uniform(&mut rng, -3.0, 3.0);
        let s = validation::gauge::uniform(&mut rng, -2.0, 2.0).exp2();
        let a = [validation::gauge::uniform(&mut rng, -1.0, 1.0) * s, 0.7 * s];
        let id = Gauge::identity();
        let moved = Gauge { a, theta, s, ..id };
        let i0 = s * s + a[0] * a[0] + a[1] * a[1];
        near(
            leaky(&moved.act(&x), Leak::Com),
            blocks(&momenta_times(&x, (i0 / (s * s)).sqrt().sqrt())),
            "Com",
        );
        let u = [0.3, -0.2];
        let boosted = Gauge { u, ..id }.act(&x);
        // No mirror: `C` keeps the parity, so `Π·x` is another system (R-865).
        let y = Gauge { theta, s, ..id }.act(&boosted);
        near(leaky(&y, Leak::Boost), blocks(&boosted), "Boost");
        let turned = Gauge { theta, ..id }.act(&x);
        near(
            leaky(&Gauge { theta, s, a, ..id }.act(&x), Leak::Rotate),
            blocks(&turned),
            "Rotate",
        );
        near(
            leaky(&Gauge { s, a, ..id }.act(&x), Leak::Scale),
            blocks(&momenta_times(&x, 1.0 / s.sqrt())),
            "Scale",
        );
    }
}

#[test]
fn inspector_leak_states() {
    check_leak_states(encode_leaky);
}

negative_control!(
    inspector_leak_states,
    "a boost leak that leaves the momentum in, unturned, must fail",
    expected = "the Boost leak's state",
    check_leak_states(|x, leak| match leak {
        Leak::Boost => {
            let c = kernel::canon::canonicalise(x);
            let total = [0, 1].map(|k| x.p.iter().map(|p| p[k]).sum::<f64>());
            let mut ic = c.ic;
            for (p, m) in ic.p.iter_mut().zip(x.m) {
                *p = [p[0] + m * total[0], p[1] + m * total[1]];
            }
            blocks(&ic)
        }
        _ => encode_leaky(x, leak),
    })
);

/// Under `E` itself every handle holds `z` within the gate's bound on a small sample, and a leaky `E` does not.
fn check_holds(leak: Leak) {
    let worst_gap = handle_samples(&handles_input(500, leak))
        .iter()
        .flat_map(|s| handle_gaps(s, leak))
        .fold(0.0, f64::max);
    assert!(
        worst_gap <= 1.6e-14,
        "{leak:?}: a handle moves z by {worst_gap:e}"
    );
}

#[test]
fn inspector_handles_hold() {
    check_holds(Leak::None);
}

negative_control!(
    inspector_handles_hold,
    "the scale leak must fail",
    expected = "a handle moves z",
    check_holds(Leak::Scale)
);

// ── The CoM and the round trip ───────────────────────────────────────────────────────────────────────────────────

/// `n/2⁵⁴`, exactly.
fn dyadic(n: i64) -> f64 {
    n as f64 * (-54f64).exp2()
}

/// `com` reads the state's own CoM, not its reading's rounding: on dyadic masses and positions of 54-bit numerators,
/// whose products need 108 bits, against the exact sum in integers, rounded once; and a known CoM, `2⁻⁵⁰` off the
/// origin, exactly.
fn check_com(read: fn(&Ic<f64>) -> f64) {
    let mut rng = SplitMix::new(17);
    let mut num = || (rng.next_u64() >> 11) as i64 | 1 << 52;
    let mut worst_rel = 0.0f64;
    for _ in 0..500 {
        let m: [i64; 3] = std::array::from_fn(|_| num() >> 2);
        let rx: [i64; 3] = std::array::from_fn(|_| num());
        let sign = [1i128, -1, 1];
        let exact: i128 = (0..3).map(|i| sign[i] * m[i] as i128 * rx[i] as i128).sum();
        let x = Ic {
            m: m.map(dyadic),
            r: std::array::from_fn(|i| [sign[i] as f64 * dyadic(rx[i]), 0.0]),
            p: [[0.0; 2]; 3],
        };
        let want = (exact as f64 * (-108f64).exp2()).abs();
        let got = read(&x);
        worst_rel = worst_rel.max((got - want).abs() / want);
    }
    assert!(
        worst_rel <= 1e-25,
        "the CoM read is not the state's own: relative error {worst_rel:e}"
    );
    let known = Ic {
        m: [0.5, 0.25, 0.25],
        r: [[-0.5, 0.0], [0.5, 0.5], [0.5, -0.5]].map(|v| [v[0] + (-50f64).exp2(), v[1]]),
        p: [[0.0; 2]; 3],
    };
    assert_eq!(read(&known), (-50f64).exp2(), "a CoM of 2⁻⁵⁰");
}

#[test]
fn inspector_com() {
    check_com(com);
}

negative_control!(
    inspector_com,
    "a plain sum, each product rounded, must fail",
    expected = "the CoM read is not the state's own",
    check_com(|x| {
        let axis = |k: usize| (0..3).map(|i| x.m[i] * x.r[i][k]).sum::<f64>();
        axis(0).hypot(axis(1))
    })
);

/// The round trip: under the defaults within the gate's bound with the CoM within [`COM_BOUND`]; a shift moves the CoM
/// to `√2·shift` and leaves the round trip's bits alone; the swapped links move `z` by order 1.
fn check_trips(kind: EncodeKind, bound: f64) {
    let i = roundtrip_input(500, kind, 0.0);
    let z = latents(&i);
    assert_eq!(z.len(), 500, "the sample count");
    assert_eq!(z, latents(&i), "one seed, one list");
    for &v in &z {
        let (gap, c) = round_trip(v, kind, 0.0);
        assert!(
            gap <= bound,
            "a round trip of {gap:e} past {bound:e} at {v:?}"
        );
        assert!(c <= COM_BOUND, "a canonical CoM of {c:e} at {v:?}");
        let shift = (-50f64).exp2();
        let (moved, c) = round_trip(v, kind, shift);
        assert_eq!(moved, gap, "the shift moves the round trip");
        assert!(
            (c - std::f64::consts::SQRT_2 * shift).abs() <= 2e-16,
            "a shift of {shift:e} reads a CoM of {c:e}"
        );
    }
}

#[test]
fn inspector_round_trip() {
    check_trips(EncodeKind::Defaults, 1.2e-13);
    let far = latents(&roundtrip_input(64, EncodeKind::Mismatched, 0.0))
        .into_iter()
        .map(|v| round_trip(v, EncodeKind::Mismatched, 0.0).0)
        .fold(f64::INFINITY, f64::min);
    assert!(far > 1e-3, "a mismatched round trip within {far:e}");
}

negative_control!(
    inspector_round_trip,
    "the swapped links must fail",
    expected = "a round trip of",
    check_trips(EncodeKind::Mismatched, 1.2e-13)
);

/// RQ-475's families (R-1018): `n` equilateral and `2n` collinear states, `n` in a random gauge and the same `n` on
/// the axis; the axis members every one judged bit for bit, both `z_β` images reached, so that check is not empty;
/// both orientations among the equilateral inputs; no state's clamp bit set
/// by `β`; every collinear member with `λ̃_y` exactly `±0` on `C(x)` at its `z_β` image bit for bit, every other within
/// the collinear tolerance on `|λ̃_y|`; `|w − w_in|` and `|w|` on `C(x)` within the proposed bounds; the masses across
/// the mass block.
fn check_shapes(n: u32, s: &Shapes) {
    let n = n as usize;
    assert!(
        s.pole.len() == n
            && s.n() == n
            && s.equator.len() == 2 * n
            && s.round.len() == 2 * n
            && s.exact.len() + s.line.len() == 2 * n,
        "the families' counts"
    );
    assert!(
        s.axis_exact() == n && s.exact.iter().all(|&i| i < 2 * n),
        "an axis member is not judged bit for bit: {} of {n}",
        s.axis_exact()
    );
    assert!(
        s.images[0] > 0 && s.images[1] > 0 && s.images[0] + s.images[1] == s.exact_at_image,
        "the bit-for-bit members do not reach both z_β images: {:?}",
        s.images
    );
    assert!(
        s.orientations[0] > 0
            && s.orientations[1] > 0
            && s.orientations[0] + s.orientations[1] == n,
        "the equilateral inputs are not both orientations: {:?}",
        s.orientations
    );
    assert_eq!(s.beta_bit, [0, 0], "z_β's clamp bits by family");
    assert_eq!(
        s.exact_at_image,
        s.exact.len(),
        "a bit-for-bit member's z_β is not at its image"
    );
    assert!(
        worst(&s.pole).0 <= POLE_BOUND
            && worst(&s.equator).0 <= EQUATOR_BOUND
            && worst(&s.line).0 <= COLLINEAR_TOL,
        "a w or λ̃_y on C(x) past its bound"
    );
    let spread = |k: usize| {
        let r: Vec<f64> = s.masses.iter().map(|m| (m[k] / m[0]).ln()).collect();
        r.iter().any(|&x| x > 2.0) && r.iter().any(|&x| x < -2.0)
    };
    assert!(
        s.masses.len() == 2 * n
            && s.masses
                .iter()
                .all(|m| (m.iter().sum::<f64>() - 1.0).abs() < 1e-15)
            && spread(1)
            && spread(2),
        "the collinear masses do not spread across the mass block"
    );
}

#[test]
fn inspector_shapes() {
    check_shapes(200, &plain(200));
}

negative_control!(
    inspector_shapes,
    "a family one short must fail",
    expected = "the families' counts",
    {
        let mut s = plain(200);
        s.pole.pop();
        check_shapes(200, &s)
    }
);

/// The pole's bound is 2× the worst measured `|w − 1|`, `2⁻⁵²`, exactly: `2⁻⁵¹`, two ulps of 1. Just above 1,
/// `|w − 1|` takes only multiples of `2⁻⁵²`, so a `w` two ulps above 1 sits on the bound and passes, three ulps fail.
fn check_pole_bound(bound: f64) {
    let gap = |ulps: u64| f64::from_bits(1.0f64.to_bits() + ulps) - 1.0;
    assert!(
        bound == 2.0 * gap(1) && gap(2) <= bound && gap(3) > bound,
        "the pole's bound {bound:e} is not two ulps of 1, 2⁻⁵¹"
    );
}

#[test]
fn inspector_pole_bound() {
    check_pole_bound(POLE_BOUND);
}

negative_control!(
    inspector_pole_bound,
    "the 4.4e-16 rounding, 1.98× the worst, must fail",
    expected = "is not two ulps of 1",
    check_pole_bound(4.4e-16)
);

/// The equator's `|w|` is read on `C(x)`, within its bound (RQ-624).
fn check_equator_state(s: &Shapes) {
    let w = worst(&s.equator).0;
    assert!(
        w <= EQUATOR_BOUND,
        "the equator's |w|, {w:e}, past its bound"
    );
}

#[test]
fn inspector_equator_state() {
    check_equator_state(&plain(200));
}

negative_control!(
    inspector_equator_state,
    "the collinear states 1000 ulps of 1 off the line must fail the equator's bound",
    expected = "past its bound",
    check_equator_state(&shape_families(
        5,
        200,
        ShapeControls {
            off_line: 1000,
            ..ShapeControls::default()
        }
    ))
);

/// The controls' families (R-1018; R-176): each bit-for-bit member's `z_β` one ulp off fails the comparison; the
/// collinear states `off_line` ulps of 1 off the line are caught by `|w|` on `C(x)`, several times its bound; `L⁻` read
/// against `+1`, and `w` read as `|w|`, each put the `L⁻` inputs about 2 from `w_in`; a clamp on `β` sets every
/// collinear state's bit; no control moves a family it does not name.
fn check_shape_controls(off_line: u32) {
    let base = plain(200);
    let with = |c: ShapeControls| shape_families(5, 200, c);
    assert!(
        !base.exact.is_empty(),
        "no collinear member is judged bit for bit"
    );
    let nudged = with(ShapeControls {
        beta_nudge: true,
        ..ShapeControls::default()
    });
    assert_eq!(
        nudged.exact_at_image, 0,
        "a z_β one ulp off its image is at it"
    );
    let lifted = with(ShapeControls {
        off_line,
        ..ShapeControls::default()
    });
    let w = worst(&lifted.equator).0;
    assert!(
        w > 4.0 * EQUATOR_BOUND,
        "a state {off_line} ulps off the line is not caught: max |w| {w:e}"
    );
    for pole in [PoleControl::PlusOne, PoleControl::Mirrors] {
        let read = with(ShapeControls {
            pole,
            ..ShapeControls::default()
        });
        let top = worst(&read.pole).0;
        assert!(
            (top - 2.0).abs() < 1e-12 && read.equator == base.equator,
            "the pole control {pole:?} does not put an L⁻ input 2 from w_in: max {top:e}"
        );
    }
    let clamped = with(ShapeControls {
        beta_clamp: true,
        ..ShapeControls::default()
    });
    assert_eq!(
        clamped.beta_bit,
        [0, 400],
        "a clamp on β does not set the collinear bits"
    );
    assert!(
        nudged.pole == base.pole && lifted.pole == base.pole && clamped.pole == base.pole,
        "a control moves the equilateral family"
    );
}

#[test]
fn inspector_shape_controls() {
    check_shape_controls(1000);
}

negative_control!(
    inspector_shape_controls,
    "one ulp off the line is below the chart's resolution and must not be caught (RQ-624)",
    expected = "ulps off the line is not caught",
    check_shape_controls(1)
);

/// `below` is the float just below a measurement, and below 0 at 0.
fn check_below(f: fn(f64) -> f64) {
    for w in [
        f64::EPSILON,
        6.765e-14,
        1.0,
        f64::MIN_POSITIVE,
        f64::from_bits(1),
    ] {
        let b = f(w);
        assert!(
            b < w && f64::from_bits(b.to_bits() + 1) == w,
            "below({w:e}) is {b:e}, not the float just below"
        );
    }
    assert!(f(0.0) < 0.0, "below(0) is not below 0");
}

#[test]
fn inspector_below() {
    check_below(below);
}

negative_control!(
    inspector_below,
    "a relative step of one epsilon must fail at 1",
    expected = "not the float just below",
    check_below(|w| w * (1.0 - f64::EPSILON))
);

// ── The gates ────────────────────────────────────────────────────────────────────────────────────────────────────

/// Each gate refuses an empty input and an input that is not its own, naming why.
fn check_refusals(handles_ics: u32, roundtrip_samples: u32) {
    let h = InspectorHandlesGate::judge(
        &config(HANDLES),
        "t",
        &handles_input(handles_ics, Leak::None),
    );
    assert!(
        h.as_ref().is_err_and(|e| e.contains("no ICs")),
        "an empty handles input is not refused: {:?}",
        h.map(|r| r.verdict)
    );
    let r = InspectorRoundtripGate::judge(
        &config(ROUNDTRIP),
        "t",
        &roundtrip_input(roundtrip_samples, EncodeKind::Defaults, 0.0),
    );
    assert!(
        r.as_ref().is_err_and(|e| e.contains("no samples")),
        "an empty round-trip input is not refused: {:?}",
        r.map(|r| r.verdict)
    );
    let bad = serde_json::json!({ "description": "x", "seed": 1 });
    let got = InspectorHandlesGate.run(&config(HANDLES), "bad.json", &bad);
    assert!(
        got.as_ref()
            .is_err_and(|e| e.contains("is not an inspector-handles input")),
        "a bad handles input is not refused"
    );
    let got = InspectorRoundtripGate.run(&config(ROUNDTRIP), "bad.json", &bad);
    assert!(
        got.as_ref()
            .is_err_and(|e| e.contains("is not an inspector-roundtrip input")),
        "a bad round-trip input is not refused"
    );
}

#[test]
fn inspector_refusals() {
    check_refusals(0, 0);
}

negative_control!(
    inspector_refusals,
    "a non-empty input must not be refused",
    expected = "an empty handles input is not refused",
    check_refusals(1, 0)
);

/// A radius is refused unless finite and positive, `ball` never returning otherwise: 0, −0, a negative, NaN and ±∞
/// are refused, the least positive normal and 4 are not; and both judges refuse a radius of 0 and of NaN before drawing.
fn check_radius(refusal: fn(f64) -> Option<String>) {
    for bad in [0.0, -0.0, -4.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(
            refusal(bad).is_some_and(|e| e.contains("is not finite and positive")),
            "the radius {bad} is not refused"
        );
    }
    for good in [f64::MIN_POSITIVE, 4.0] {
        assert_eq!(refusal(good), None, "the radius {good} is refused");
    }
    for bad in [0.0, f64::NAN] {
        let h = InspectorHandlesGate::judge(
            &config(HANDLES),
            "t",
            &HandlesInput {
                radius: bad,
                ..handles_input(4, Leak::None)
            },
        );
        let r = InspectorRoundtripGate::judge(
            &config(ROUNDTRIP),
            "t",
            &RoundtripInput {
                radius: bad,
                ..roundtrip_input(4, EncodeKind::Defaults, 0.0)
            },
        );
        assert!(
            h.is_err_and(|e| e.contains("radius")) && r.is_err_and(|e| e.contains("radius")),
            "a gate draws at the radius {bad}"
        );
    }
}

#[test]
fn inspector_radius_refused() {
    check_radius(radius_refusal);
}

negative_control!(
    inspector_radius_refused,
    "a refusal that admits an infinite radius must fail",
    expected = "the radius inf is not refused",
    check_radius(|r| if r > 0.0 { None } else { radius_refusal(r) })
);

/// The judges' verdicts and lines: under `E` a pass naming each handle and the margin; a leak or a shift a fail naming
/// the failing check and the control; held lines only where the input draws shapes.
fn check_reports(tight: f64) {
    let mut c = config(HANDLES);
    c.threshold.value = tight;
    let pass = InspectorHandlesGate::judge(&c, "t", &handles_input(200, Leak::None)).unwrap();
    assert_eq!(pass.verdict, Verdict::Pass, "E fails the handles gate");
    assert_eq!(pass.scatter.len(), 4, "a line per handle");
    for (line, h) in pass.scatter.iter().zip(Handle::ALL) {
        assert!(
            line.starts_with(&format!("{}: ‖Δz‖: max ", h.word()))
                && line.contains("; median ")
                && line.ends_with("over 200 samples"),
            "a handle's scatter line: {line}"
        );
    }
    assert!(
        pass.negative_results
            .iter()
            .all(|l| l.contains("0 of 200 beyond") && l.contains("margin")),
        "a pass's lines: {:?}",
        pass.negative_results
    );
    let fail = InspectorHandlesGate::judge(&c, "t", &handles_input(200, Leak::Rotate)).unwrap();
    assert_eq!(fail.verdict, Verdict::Fail, "a rotation leak passes");
    assert!(
        fail.negative_results[2].starts_with("rotate-all: 200 of 200 beyond")
            && fail
                .negative_results
                .last()
                .unwrap()
                .contains("Rotate step dropped"),
        "a leak's lines: {:?}",
        fail.negative_results
    );
    let rc = config(ROUNDTRIP);
    let mut i = roundtrip_input(200, EncodeKind::Defaults, 0.0);
    let pass = InspectorRoundtripGate::judge(&rc, "t", &i).unwrap();
    assert_eq!(pass.verdict, Verdict::Pass, "E fails the round-trip gate");
    assert_eq!(pass.scatter.len(), 2, "no shape lines without shapes");
    i.shift = (-50f64).exp2();
    let shifted = InspectorRoundtripGate::judge(&rc, "t", &i).unwrap();
    assert_eq!(shifted.verdict, Verdict::Fail, "a shifted CoM passes");
    assert!(
        shifted.negative_results[0].contains("0 of 200 beyond")
            && shifted.negative_results[1].contains("200 of 200 beyond")
            && shifted
                .negative_results
                .last()
                .unwrap()
                .contains("the CoM check must fail"),
        "a shift's lines: {:?}",
        shifted.negative_results
    );
    i.shift = 0.0;
    i.encode = EncodeKind::Mismatched;
    let swapped = InspectorRoundtripGate::judge(&rc, "t", &i).unwrap();
    assert_eq!(swapped.verdict, Verdict::Fail, "the swapped links pass");
    assert!(
        swapped
            .negative_results
            .last()
            .unwrap()
            .contains("every link of the defaults swapped"),
        "a swap's lines: {:?}",
        swapped.negative_results
    );
}

#[test]
fn inspector_reports() {
    check_reports(1.6e-14);
}

negative_control!(
    inspector_reports,
    "a threshold at rounding's own scale must fail E",
    expected = "E fails the handles gate",
    check_reports(1e-16)
);

/// The round trip's shape checks (REQ-VAL-022, R-1018): judged under the proposed bounds, each line naming its check;
/// each control fails its own check only, its line saying so; a control without shapes refused.
fn check_shape_judge(bounds: ShapeBounds) {
    let rc = config(ROUNDTRIP);
    let mut i = roundtrip_input(50, EncodeKind::Defaults, 0.0);
    i.shapes = 101;
    i.bounds = bounds;
    let pass = InspectorRoundtripGate::judge(&rc, "t", &i).unwrap();
    assert_eq!(pass.verdict, Verdict::Pass, "the shape checks fail E");
    let neg = &pass.negative_results;
    assert!(
        neg.len() == 9
            && neg[2].contains("clamp bit set in 0 of 202 collinear and 0 of 101 equilateral states; passes")
            && neg[3].starts_with(
                "z_β bit for bit: 101 of 202 collinear members have λ̃_y exactly ±0 on C(x) (0 of 101 in a random \
                 gauge, 101 of 101 on the axis), "
            )
            && neg[3].ends_with("; passes")
            && neg[4].starts_with("the equilateral inputs: ")
            && neg[5].starts_with("the pole's |w − w_in| on C(x): 0 of 101 beyond 4.441e-16")
            && neg[6].starts_with("the equator's |w| on C(x): 0 of 202 beyond 2.500e-13")
            && neg[7].starts_with("the collinear line's |λ̃_y| on C(x)")
            && neg[8].ends_with("proposed, provisional (REQ-VAL-121, R-71)"),
        "the shape checks' lines: {neg:?}"
    );
    assert!(
        pass.scatter.len() == 6
            && pass.scatter[2].starts_with("|w − w_in| on C(x), equal-mass equilateral")
            && pass.scatter[3].starts_with("|w| on C(x), collinear: max ")
            && pass.scatter[4].starts_with("|λ̃_y| on C(x), collinear")
            && pass.scatter[5].starts_with("|w| on D(E(x)), collinear, reported, not judged"),
        "the shape scatter: {:?}",
        pass.scatter
    );
    let judge = |i: &RoundtripInput| InspectorRoundtripGate::judge(&rc, "t", i).unwrap();
    let fails_only = |r: &validation::gate::report::GateReport, k: usize, note: &str| {
        r.verdict == Verdict::Fail
            && [2, 3, 5, 6, 7]
                .iter()
                .all(|&j| r.negative_results[j].ends_with("fails") == (j == k))
            && r.negative_results[9].contains(note)
    };
    i.beta_nudge = true;
    let r = judge(&i);
    assert!(
        fails_only(&r, 3, "the bit-for-bit check must fail"),
        "the nudge's lines: {:?}",
        r.negative_results
    );
    i.beta_nudge = false;
    i.off_line = 1000;
    let r = judge(&i);
    assert!(
        r.verdict == Verdict::Fail
            && r.negative_results[6].contains("; the worst, ")
            && r.negative_results[9].contains("moved 1000 ulps of 1 off the line"),
        "the lift's lines: {:?}",
        r.negative_results
    );
    i.off_line = 0;
    for (pole, note) in [
        (PoleControl::PlusOne, "read against w_in = +1"),
        (PoleControl::Mirrors, "a decoder that still mirrors"),
    ] {
        i.pole = pole;
        let r = judge(&i);
        assert!(
            fails_only(&r, 5, note),
            "the pole control {pole:?}'s lines: {:?}",
            r.negative_results
        );
    }
    i.pole = PoleControl::Own;
    i.beta_clamp = true;
    let r = judge(&i);
    assert!(
        fails_only(&r, 2, "a clamp on β"),
        "the β clamp's lines: {:?}",
        r.negative_results
    );
    i.beta_clamp = false;
    i.bounds = ShapeBounds::BelowMeasurement;
    let r = judge(&i);
    assert!(
        r.verdict == Verdict::Fail
            && r.negative_results[5].ends_with("fails")
            && r.negative_results[6].ends_with("fails")
            && !r.negative_results[7].ends_with("fails")
            && r.negative_results[8].contains("one ulp below its own measurement"),
        "the tightened bounds' lines: {:?}",
        r.negative_results
    );
    i.bounds = ShapeBounds::CollinearBelowMeasurement;
    let r = judge(&i);
    assert!(
        r.verdict == Verdict::Fail
            && !r.negative_results[5].ends_with("fails")
            && !r.negative_results[6].ends_with("fails")
            && r.negative_results[7].ends_with("fails")
            && r.negative_results[8].contains("the collinear tolerance one ulp below"),
        "the tightened tolerance's lines: {:?}",
        r.negative_results
    );
    i.shapes = 0;
    for (off_line, beta_nudge, bounds, pole, beta_clamp) in [
        (1, false, ShapeBounds::Proposed, PoleControl::Own, false),
        (0, true, ShapeBounds::Proposed, PoleControl::Own, false),
        (
            0,
            false,
            ShapeBounds::BelowMeasurement,
            PoleControl::Own,
            false,
        ),
        (
            0,
            false,
            ShapeBounds::CollinearBelowMeasurement,
            PoleControl::Own,
            false,
        ),
        (0, false, ShapeBounds::Proposed, PoleControl::PlusOne, false),
        (0, false, ShapeBounds::Proposed, PoleControl::Mirrors, false),
        (0, false, ShapeBounds::Proposed, PoleControl::Own, true),
    ] {
        let r = InspectorRoundtripGate::judge(
            &rc,
            "t",
            &RoundtripInput {
                off_line,
                beta_nudge,
                bounds,
                pole,
                beta_clamp,
                ..i.clone()
            },
        );
        assert!(
            r.is_err_and(|e| e.contains("a shape control with no shapes")),
            "a shape control without shapes is not refused"
        );
    }
    i.bounds = ShapeBounds::Proposed;
    assert!(
        InspectorRoundtripGate::judge(&rc, "t", &i).is_ok(),
        "no shapes and no control is refused"
    );
}

#[test]
fn inspector_shape_judge() {
    check_shape_judge(ShapeBounds::Proposed);
}

negative_control!(
    inspector_shape_judge,
    "bounds below the measurement must fail E",
    expected = "the shape checks fail E",
    check_shape_judge(ShapeBounds::BelowMeasurement)
);

/// The Inspector's Randomise: masses in ratio within `[0.4, 1.8]`'s and summing to 1, positions within `±0.9`,
/// velocities `pᵢ/mᵢ` within `±0.6`, each body's each component reaching across its range.
fn check_randomise_ic(draw: fn(&mut SplitMix) -> Ic<f64>) {
    let mut rng = SplitMix::new(23);
    let xs: Vec<Ic<f64>> = (0..2000).map(|_| draw(&mut rng)).collect();
    let (lo, hi) = (0.4 / 1.8, 1.8 / 0.4);
    let mut ratios = Vec::new();
    for x in &xs {
        assert!(
            (x.m.iter().sum::<f64>() - 1.0).abs() <= 2.0 * f64::EPSILON,
            "the masses do not sum to 1: {:?}",
            x.m
        );
        for (a, b) in [(0, 1), (1, 2), (2, 0)] {
            let q = x.m[a] / x.m[b];
            assert!(q > lo && q < hi, "a mass ratio {q} outside [0.4, 1.8]'s");
            ratios.push(q);
        }
        assert!(
            x.r.iter().flatten().all(|v| v.abs() <= 0.9),
            "a position past 0.9: {:?}",
            x.r
        );
        let v: Vec<f64> = (0..3).flat_map(|i| x.p[i].map(|p| p / x.m[i])).collect();
        assert!(
            v.iter().all(|w| w.abs() <= 0.6 * (1.0 + 1e-12)),
            "a velocity past 0.6: {v:?}"
        );
    }
    let reach = |pick: &dyn Fn(&Ic<f64>) -> f64, k: f64| {
        xs.iter().any(|x| pick(x) > k) && xs.iter().any(|x| pick(x) < -k)
    };
    let each = (0..3)
        .all(|i| (0..2).all(|k| reach(&|x| x.r[i][k], 0.8) && reach(&|x| x.p[i][k] / x.m[i], 0.5)));
    assert!(
        each && ratios.iter().any(|&q| q > 3.5) && ratios.iter().any(|&q| q < 1.0 / 3.5),
        "the draws do not reach across their ranges"
    );
}

#[test]
fn inspector_randomise_ic() {
    check_randomise_ic(randomise_ic);
}

negative_control!(
    inspector_randomise_ic,
    "velocities on ±1.2 must fail",
    expected = "a velocity past 0.6",
    check_randomise_ic(|rng| {
        let mut x = randomise_ic(rng);
        x.p = x.p.map(|v| v.map(|w| 2.0 * w));
        x
    })
);

/// The Randomise arm's moves: each moves only its own component, drawn on its canvas scale and reaching across it
/// (the boost to ±0.6), and the buttons at 15° and ×1.25 exactly; [`MOVES`] names them in that order.
fn check_moves(draw: fn(&mut SplitMix, f64) -> [Gauge; 6]) {
    let id = Gauge::identity();
    let mut rng = SplitMix::new(29);
    let all: Vec<[Gauge; 6]> = (0..400).map(|_| draw(&mut rng, 4.0)).collect();
    for m in &all {
        assert!(
            m[0].a.iter().all(|a| a.abs() <= 0.9) && Gauge { a: id.a, ..m[0] } == id,
            "translate-all's move: {:?}",
            m[0]
        );
        assert!(
            m[1].u.iter().all(|u| u.abs() <= 0.6) && Gauge { u: id.u, ..m[1] } == id,
            "boost-all's move: {:?}",
            m[1]
        );
        assert!(
            m[2].theta.abs() <= std::f64::consts::PI && Gauge { theta: 0.0, ..m[2] } == id,
            "rotate-all's move: {:?}",
            m[2]
        );
        assert!(
            (m[3].theta - 15f64.to_radians()).abs() < 1e-15 && Gauge { theta: 0.0, ..m[3] } == id,
            "the Rotate button: {:?}",
            m[3]
        );
        assert!(
            m[4].s.log2().abs() <= 4.0 && Gauge { s: 1.0, ..m[4] } == id,
            "scale-all's move: {:?}",
            m[4]
        );
        assert_eq!(m[5], Gauge { s: 1.25, ..id }, "the Scale button");
    }
    let reach = |pick: fn(&[Gauge; 6]) -> f64, k: f64| {
        all.iter().any(|m| pick(m) > k) && all.iter().any(|m| pick(m) < -k)
    };
    assert!(
        reach(|m| m[0].a[0], 0.8)
            && reach(|m| m[0].a[1], 0.8)
            && reach(|m| m[1].u[0], 0.55)
            && reach(|m| m[1].u[1], 0.55)
            && reach(|m| m[2].theta, 2.5)
            && reach(|m| m[4].s.log2(), 3.2),
        "the moves' sizes do not reach across their ranges"
    );
    assert_eq!(
        MOVES,
        [
            "translate-all, random",
            "boost-all, random",
            "rotate-all, random",
            "rotate-all at 15°",
            "scale-all, random",
            "scale-all at ×1.25"
        ],
        "the moves' names and order"
    );
}

#[test]
fn inspector_randomise_moves() {
    check_moves(randomise_moves);
}

negative_control!(
    inspector_randomise_moves,
    "boosts on ±0.3, short of the Randomise velocity scale, must fail",
    expected = "the moves' sizes do not reach across their ranges",
    check_moves(|rng, o| {
        let mut m = randomise_moves(rng, o);
        m[1].u = m[1].u.map(|u| u / 2.0);
        m
    })
);

/// `inside` is the open ball: a point on the sphere is outside, one an ulp within it inside; `z_β` read on the circle
/// (R-898), so `z_β = 2π − 0.1` is 0.1 from the centre.
fn check_inside(f: fn([f64; 8], f64) -> bool) {
    let tau = std::f64::consts::TAU;
    assert!(
        f([0.0, tau - 0.1, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], 1.0),
        "z_β = 2π − 0.1, 0.1 from the centre on the circle, is outside the unit ball"
    );
    let mut z = [0.0; 8];
    z[3] = 4.0;
    assert!(!f(z, 4.0), "a point on the sphere is inside");
    z[3] = f64::from_bits(4f64.to_bits() - 1);
    assert!(f(z, 4.0), "a point an ulp within the sphere is outside");
    assert!(
        !f([3.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 3.0], 4.0),
        "‖(3, …, 3)‖ is inside 4"
    );
}

#[test]
fn inspector_inside() {
    check_inside(inside);
}

negative_control!(
    inspector_inside,
    "the closed ball must fail",
    expected = "a point on the sphere is inside",
    check_inside(|z, r| z_gap(z, [0.0; 8]) <= r)
);

mod inside_on_the_line {
    use super::*;
    negative_control!(
        inspector_inside,
        "the ball on ℝ⁸, z_β read on the line, must fail",
        expected = "on the circle, is outside",
        check_inside(|z, r| z.iter().map(|x| x * x).sum::<f64>().sqrt() < r)
    );
}

/// One seed of the arm: its draws, the in-ball flags `‖E(x)‖ < radius` on the same draws, and the worst of each move
/// over all of them and over the in-ball subset; a leaky `E` is read through (its own move moves `z` by order 1).
fn check_randomise_seed(pick: fn(&RandomiseSeed, usize, bool) -> (f64, usize)) {
    let s = randomise_seed(3, 300, 4.0, 4.0, Leak::None);
    assert!(
        s.seed == 3 && s.gaps.len() == 300 && s.in_ball.len() == 300,
        "the seed's counts"
    );
    assert_eq!(
        s,
        randomise_seed(3, 300, 4.0, 4.0, Leak::None),
        "one seed, one list"
    );
    let mut rng = SplitMix::new(3);
    for k in 0..300 {
        let x = randomise_ic(&mut rng);
        let _ = randomise_moves(&mut rng, 4.0);
        let z = encode::<Defaults, f64>(&x).z.z;
        assert_eq!(s.in_ball[k], inside(z, 4.0), "draw {k}'s in-ball flag");
    }
    let n_in = s.in_ball.iter().filter(|&&b| b).count();
    assert!(
        n_in > 250 && n_in < 300,
        "the in-ball subset of 300 is {n_in}"
    );
    for k in 0..6 {
        let all = s.gaps.iter().map(|g| g[k]).fold(0.0, f64::max);
        let ball: f64 = s
            .gaps
            .iter()
            .zip(&s.in_ball)
            .filter(|(_, &b)| b)
            .map(|(g, _)| g[k])
            .fold(0.0, f64::max);
        assert_eq!(pick(&s, k, false), (all, 300), "move {k}'s worst over all");
        assert_eq!(
            pick(&s, k, true),
            (ball, n_in),
            "move {k}'s worst in the ball"
        );
    }
    let leaky = randomise_seed(3, 50, 4.0, 4.0, Leak::Scale);
    let mut v: Vec<f64> = leaky.gaps.iter().map(|g| g[5]).collect();
    v.sort_by(f64::total_cmp);
    assert!(
        v[25] > 1e-3,
        "the scale leak does not move z under ×1.25 (median {:e})",
        v[25]
    );
}

#[test]
fn inspector_randomise_seed() {
    check_randomise_seed(randomise_worst);
}

negative_control!(
    inspector_randomise_seed,
    "a worst that ignores the ball must fail",
    expected = "worst in the ball",
    check_randomise_seed(|s, k, _| randomise_worst(s, k, false))
);

/// The handles gate with the Randomise arm: a line per move after REQ-VAL-021's four, each over both seeds and the
/// in-ball subset; the verdict REQ-VAL-021's own unless `fed`, which the verdict's population catches whatever the
/// arm's values (RQ-822 point 2). *Was (TASK-M2-57):* "the arm past REQ-VAL-021's bound", asserted first, so that
/// feeding it would fail on its values; with `z_β` periodic (R-898) its maximum, 7.16×10⁻¹⁵, is within the bound.
fn check_randomise_report(fed: bool) {
    let c = config(HANDLES);
    let mut i = handles_input(50, Leak::None);
    i.randomise = Some(RandomiseArm {
        seeds: vec![1, 2],
        ics: 400,
        fed,
    });
    let arm_worst = [1, 2]
        .iter()
        .flat_map(|&s| randomise_seed(s, 400, 4.0, 4.0, Leak::None).gaps)
        .flatten()
        .fold(0.0, f64::max);
    let r = InspectorHandlesGate::judge(&c, "t", &i).unwrap();
    assert_eq!(
        r.verdict,
        Verdict::Pass,
        "the Randomise arm's maximum is read by REQ-VAL-021's verdict"
    );
    assert_eq!(r.scatter.len(), 10, "a line per handle and per move");
    for (line, word) in r.scatter[4..].iter().zip(MOVES) {
        assert!(
            line.starts_with(&format!(
                "Randomise arm (REQ-VAL-193), reported: {word}: max ‖Δz‖ "
            )) && line.contains(" over 800 draws (by seed: 1 ")
                && line.contains("in the ball ‖E(x)‖ < 4, "),
            "a move's line: {line}"
        );
    }
    assert!(
        r.negative_results
            .last()
            .unwrap()
            .contains(&format!("its verdict separate, reported until REQ-VAL-121 records its bound; its worst, {arm_worst:.3e}")),
        "the arm's line: {:?}",
        r.negative_results
    );
}

#[test]
fn inspector_randomise_report() {
    check_randomise_report(false);
}

negative_control!(
    inspector_randomise_report,
    "the arm fed into REQ-VAL-021's verdict must fail it",
    expected = "the Randomise arm's maximum is read by REQ-VAL-021's verdict",
    check_randomise_report(true)
);

/// The control (REQ-VAL-193): the arm's maximum fed into REQ-VAL-021's verdict fails it, at REQ-VAL-021's bound and
/// with the arm's maximum within it, caught by the verdict's population at the arm's seed, the lines saying so
/// (RQ-822 point 2); unfed, the same input passes. *Was (TASK-M2-57):* "within the bound it would pass", the control
/// a bound of 1 above the arm's maximum.
fn check_fed(fed: bool) {
    let c = config(HANDLES);
    let mut i = handles_input(50, Leak::None);
    i.randomise = Some(RandomiseArm {
        seeds: vec![1],
        ics: 400,
        fed,
    });
    let arm_worst = randomise_seed(1, 400, 4.0, 4.0, Leak::None)
        .gaps
        .into_iter()
        .flatten()
        .fold(0.0, f64::max);
    assert!(
        arm_worst <= c.threshold.value,
        "the arm, {arm_worst:e}, is past REQ-VAL-021's bound, so its values alone would fail it"
    );
    let r = InspectorHandlesGate::judge(&c, "t", &i).unwrap();
    let n = r.negative_results.len();
    assert!(
        r.verdict == Verdict::Fail
            && n >= 2
            && r.negative_results[n - 2].contains(
                "reads 400 draws of the Randomise distribution (seed 1) beside its 50 of g₀·D(z)"
            )
            && r.negative_results[n - 1]
                .contains("fed into REQ-VAL-021's verdict at 1.600e-14 (R-176: it must fail)"),
        "the fed arm passes: {:?}",
        r.negative_results
    );
}

#[test]
fn inspector_randomise_fed() {
    check_fed(true);
}

negative_control!(
    inspector_randomise_fed,
    "the same arm unfed must pass",
    expected = "the fed arm passes",
    check_fed(false)
);

/// The handles gate refuses a Randomise arm with no seeds or no draws, before drawing.
fn check_arm_refused(ics: u32) {
    for seeds in [vec![], vec![1]] {
        let mut i = handles_input(4, Leak::None);
        let empty = seeds.is_empty();
        i.randomise = Some(RandomiseArm {
            seeds,
            ics: if empty { 10 } else { ics },
            fed: false,
        });
        let r = InspectorHandlesGate::judge(&config(HANDLES), "t", &i);
        assert!(
            r.is_err_and(|e| e.contains("a Randomise arm with no seeds or no draws")),
            "an empty arm is not refused"
        );
    }
}

#[test]
fn inspector_randomise_refused() {
    check_arm_refused(0);
}

negative_control!(
    inspector_randomise_refused,
    "an arm with draws must not be refused",
    expected = "an empty arm is not refused",
    check_arm_refused(1)
);

/// The handles gate's `gate.json` with the Randomise arm's bound's `value` set to `value` (JSON null for none), or the
/// entry dropped when `value` is `None`: the set-bound fixture, built from the committed file so that nothing else
/// differs.
fn bound_config(value: Option<serde_json::Value>) -> GateConfig {
    let dir = root().join("fixtures/gates").join(HANDLES);
    let mut file: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("gate.json")).unwrap()).unwrap();
    match value {
        Some(v) => file["randomise_bound"]["value"] = v,
        None => {
            file.as_object_mut().unwrap().remove("randomise_bound");
        }
    }
    GateConfig::parse(&file.to_string()).unwrap()
}

/// The arm's worst over every move and seed in the in-ball subset, this file's own reading of the draws.
fn in_ball_worst(seeds: &[RandomiseSeed]) -> (f64, usize) {
    let mut w = 0.0f64;
    let mut n = 0;
    for s in seeds {
        for (g, &b) in s.gaps.iter().zip(&s.in_ball) {
            if b {
                n += 1;
                w = g.iter().fold(w, |a, &x| a.max(x));
            }
        }
    }
    (w, n)
}

/// The committed `gate.json` carries the Randomise arm's bound unrecorded: null, REQ-VAL-121's, over the in-ball
/// subset (REQ-VAL-193; the value is the owner's at the M2 gate).
fn check_committed_bound(c: &GateConfig) {
    assert_eq!(
        c.randomise_bound,
        Some(ArmBound {
            value: None,
            requirement: "REQ-VAL-121".to_owned(),
            population: Population::InBall,
        }),
        "the committed Randomise bound is not null under REQ-VAL-121 over the in-ball subset"
    );
}

#[test]
fn inspector_randomise_bound_committed() {
    check_committed_bound(&config(HANDLES));
}

negative_control!(
    inspector_randomise_bound_committed,
    "a recorded value must not read as the committed null",
    expected = "the committed Randomise bound is not null",
    check_committed_bound(&bound_config(Some(serde_json::json!(1e-13))))
);

/// REQ-VAL-193's gate at its bound: `population_worst` is the worst over every move and seed in the in-ball subset;
/// with the bound null the arm is reported and the gate passes; with it recorded at the arm's own worst, the arm passes,
/// its line naming the bound, the population and the worst. `at` is the recorded bound; the control sets it one step
/// below the worst, which must fail the arm and the gate.
fn check_bound(at: fn(f64) -> f64) {
    let arm = RandomiseArm {
        seeds: vec![1, 2],
        ics: 300,
        fed: false,
    };
    let seeds: Vec<RandomiseSeed> = arm
        .seeds
        .iter()
        .map(|&s| randomise_seed(s, arm.ics, 4.0, 4.0, Leak::None))
        .collect();
    let (w, n) = in_ball_worst(&seeds);
    assert!(n > 0 && n < 600, "the in-ball subset of 600 is {n}");
    assert_eq!(
        population_worst(&seeds, Population::InBall),
        (w, n),
        "the worst over the in-ball subset"
    );
    let all = seeds
        .iter()
        .flat_map(|s| s.gaps.iter().flatten())
        .fold(0.0f64, |a, &x| a.max(x));
    assert!(
        all > w,
        "the subset's worst, {w:e}, is the full distribution's, {all:e}, so the test cannot tell them apart"
    );
    let mut i = handles_input(50, Leak::None);
    i.randomise = Some(arm);
    let null =
        InspectorHandlesGate::judge(&bound_config(Some(serde_json::Value::Null)), "t", &i).unwrap();
    assert_eq!(null.verdict, Verdict::Pass, "a null bound fails the arm");
    assert!(
        null.negative_results.last().unwrap().contains(&format!(
            "reported until REQ-VAL-121 records its bound; its worst, {all:.3e}, is not read by REQ-VAL-021's verdict \
             (R-551); over the in-ball subset, {n} draws, {w:.3e}"
        )),
        "the null bound's line: {:?}",
        null.negative_results
    );
    let b = at(w);
    let set =
        InspectorHandlesGate::judge(&bound_config(Some(serde_json::json!(b))), "t", &i).unwrap();
    let line = set.negative_results.last().unwrap();
    assert!(
        set.verdict == Verdict::Pass,
        "the arm fails at bound {b:e}, its worst {w:e}: {line}"
    );
    assert!(
        line.contains(&format!(
            "gated at its recorded bound {b:.3e} (REQ-VAL-121) over the in-ball subset, {n} draws: its worst, \
             {w:.3e}, passes"
        )),
        "the set bound's line: {line}"
    );
}

#[test]
fn inspector_randomise_bound() {
    check_bound(|w| w);
}

negative_control!(
    inspector_randomise_bound,
    "a bound set below the arm's measured worst must fail the arm",
    expected = "the arm fails at bound",
    check_bound(below)
);

/// A recorded bound fails the arm above it, the line saying so, and the arm's verdict joins the gate's; it never
/// moves REQ-VAL-021's: the threshold stays 1.6×10⁻¹⁴, its four judged lines are those without the arm, and a bound
/// far above the arm does not rescue a rotation leak. `fed` is the control's: the arm read by REQ-VAL-021's verdict.
fn check_bound_separate(fed: bool) {
    let arm = RandomiseArm {
        seeds: vec![1],
        ics: 300,
        fed,
    };
    let seeds = [randomise_seed(1, 300, 4.0, 4.0, Leak::None)];
    let (w, _) = in_ball_worst(&seeds);
    let low = bound_config(Some(serde_json::json!(below(w))));
    let mut i = handles_input(50, Leak::None);
    i.randomise = Some(arm);
    let r = InspectorHandlesGate::judge(&low, "t", &i).unwrap();
    assert_eq!(r.verdict, Verdict::Fail, "the arm passes above its bound");
    assert!(
        r.negative_results[4].contains(&format!("its worst, {w:.3e}, fails")),
        "the failing arm's line: {:?}",
        r.negative_results
    );
    let high = bound_config(Some(serde_json::json!(1.0)));
    assert_eq!(
        high.threshold.value, 1.6e-14,
        "REQ-VAL-021's threshold moved"
    );
    let with = InspectorHandlesGate::judge(&high, "t", &i).unwrap();
    let without = InspectorHandlesGate::judge(&high, "t", &handles_input(50, Leak::None)).unwrap();
    assert_eq!(
        with.verdict,
        Verdict::Pass,
        "REQ-VAL-021's verdict reads the Randomise arm"
    );
    assert_eq!(
        with.negative_results[..4],
        without.negative_results[..4],
        "the arm's bound moves REQ-VAL-021's judged lines"
    );
    let mut leak = i.clone();
    leak.leak = Leak::Rotate;
    assert_eq!(
        InspectorHandlesGate::judge(&high, "t", &leak)
            .unwrap()
            .verdict,
        Verdict::Fail,
        "the arm's bound rescues a failing REQ-VAL-021 arm"
    );
}

#[test]
fn inspector_randomise_bound_separate() {
    check_bound_separate(false);
}

negative_control!(
    inspector_randomise_bound_separate,
    "the arm fed into REQ-VAL-021's verdict must fail it",
    expected = "REQ-VAL-021's verdict reads the Randomise arm",
    check_bound_separate(true)
);

/// With a bound recorded and no draw in the in-ball subset, the arm is not measured, and fails; `radius` is the
/// ball's, the control's large enough for draws to fall in it.
fn check_empty_population(radius: f64) {
    let seeds = [randomise_seed(1, 100, radius, 4.0, Leak::None)];
    let bound = ArmBound {
        value: Some(1.0),
        requirement: "REQ-VAL-121".to_owned(),
        population: Population::InBall,
    };
    let (v, line) = arm_verdict(&seeds, 0.0, &bound);
    assert!(
        v == Verdict::Fail && line.contains("no draw in the in-ball subset"),
        "an empty population passes: {line}"
    );
}

#[test]
fn inspector_randomise_empty_population() {
    check_empty_population(1e-3);
}

negative_control!(
    inspector_randomise_empty_population,
    "a population with draws must pass a bound far above it",
    expected = "an empty population passes",
    check_empty_population(4.0)
);

/// A `gate.json` without the arm's bound refuses an input that runs the arm, before drawing; and a bound naming a
/// requirement that is not a calibration requirement is refused (R-71). `drop` is the control's: the entry kept.
fn check_bound_refused(drop: bool) {
    let c = if drop {
        bound_config(None)
    } else {
        config(HANDLES)
    };
    assert!(
        c.randomise_bound.is_none() == drop,
        "the entry is not dropped"
    );
    let mut i = handles_input(4, Leak::None);
    assert!(
        InspectorHandlesGate::judge(&c, "t", &i).is_ok(),
        "an input without the arm is refused"
    );
    i.randomise = Some(RandomiseArm {
        seeds: vec![1],
        ics: 10,
        fed: false,
    });
    let r = InspectorHandlesGate::judge(&c, "t", &i);
    assert!(
        r.is_err_and(
            |e| e.contains("gate.json names no bound for the Randomise arm, not even null")
        ),
        "an arm with no bound is not refused"
    );
    let text = std::fs::read_to_string(
        root()
            .join("fixtures/gates")
            .join(HANDLES)
            .join("gate.json"),
    )
    .unwrap()
    .replace(
        r#""randomise_bound": { "value": null, "requirement": "REQ-VAL-121""#,
        r#""randomise_bound": { "value": null, "requirement": """#,
    );
    let e = GateConfig::parse(&text).unwrap_err();
    assert!(
        e.contains("the Randomise arm's bound names no source requirement"),
        "a bound naming no source is not refused: {e}"
    );
}

#[test]
fn inspector_randomise_bound_refused() {
    check_bound_refused(true);
}

negative_control!(
    inspector_randomise_bound_refused,
    "an arm with its bound named must not be refused",
    expected = "an arm with no bound is not refused",
    check_bound_refused(false)
);

/// The runner on `root`'s fixtures gives every input of both gates its expected outcome.
fn check_fixtures(root: &Path) {
    let out = validation::kept_path!("inspector_gates");
    for name in [HANDLES, ROUNDTRIP] {
        let result = gate::run(root, name, &out);
        assert!(
            result.is_ok(),
            "{name}'s fixtures do not give their expected outcomes: {result:?}"
        );
    }
}

#[test]
fn inspector_fixtures() {
    check_fixtures(&root());
}

negative_control!(
    inspector_fixtures,
    "a leak's fixture expected to pass must fail the run",
    expected = "fixtures do not give their expected outcomes",
    {
        let copy = validation::kept_path!("inspector_copy");
        for name in [HANDLES, ROUNDTRIP] {
            let dir = copy.join("fixtures/gates").join(name);
            std::fs::create_dir_all(&dir).unwrap();
            for entry in std::fs::read_dir(root().join("fixtures/gates").join(name)).unwrap() {
                let path = entry.unwrap().path();
                std::fs::copy(&path, dir.join(path.file_name().unwrap())).unwrap();
            }
        }
        let leak = copy
            .join("fixtures/gates")
            .join(HANDLES)
            .join("leak_scale.json");
        let text = std::fs::read_to_string(&leak)
            .unwrap()
            .replace(r#""expected": "fail""#, r#""expected": "pass""#);
        std::fs::write(&leak, text).unwrap();
        check_fixtures(&copy)
    }
);

/// The inspector gate's random ICs, handles and centre-of-mass reading.
mod random_ics {
    use kernel::canon::canonicalise;
    use kernel::decode::{self, Ic, Latent};
    use kernel::encode::encode;
    use kernel::generated::links::Defaults;
    use validation::eps_phys::EncodeKind;
    use validation::inspector::round_trip;
    use validation::negative_control;

    /// The handle-move bound.
    const HANDLE_BOUND: f64 = 1.6e-14;
    /// The round-trip bound.
    const TRIP_BOUND: f64 = 1.2e-13;
    /// The canonical-CoM bound.
    const COM_BOUND: f64 = 1.7e-16;
    /// The handle-move and round-trip sample counts.
    const N: usize = 20_000;

    /// SplitMix64, this file's own generator.
    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        }

        /// Uniform on `[lo, hi)`.
        fn on(&mut self, lo: f64, hi: f64) -> f64 {
            lo + (hi - lo) * ((self.next() >> 11) as f64 * (-53f64).exp2())
        }
    }

    fn z_of(x: &Ic<f64>) -> [f64; 8] {
        encode::<Defaults, f64>(x).z.z
    }

    /// `‖a − b‖` on the latent space: Euclidean, with `z_β`'s difference (component 1) taken on the circle, the nearest of
    /// the differences `2πk` apart. `z_β` is a periodic angle now, so `z` and `z + 2π·e_β` are one point, and
    /// the encode returns one period's value whichever the decode was given. *Was:* the Euclidean norm on ℝ⁸.
    fn gap(a: [f64; 8], b: [f64; 8]) -> f64 {
        let tau = std::f64::consts::TAU;
        let mut sum = 0.0;
        for k in 0..8 {
            let mut d = a[k] - b[k];
            if k == 1 {
                d = d.rem_euclid(tau);
                d = d.min(tau - d);
            }
            sum += d * d;
        }
        sum.sqrt()
    }

    /// The Inspector's Randomise: masses on `[0.4, 1.8]`, normalised to `Σmᵢ = 1` exactly (the last as `1 − m₀ − m₁`),
    /// positions on `±0.9`, velocities on `±0.6`, `p = m·v`. The CoM and the total momentum are left as drawn.
    fn randomise(rng: &mut Rng) -> Ic<f64> {
        let raw: [f64; 3] = std::array::from_fn(|_| rng.on(0.4, 1.8));
        let total: f64 = raw.iter().sum();
        let (m0, m1) = (raw[0] / total, raw[1] / total);
        let m = [m0, m1, 1.0 - m0 - m1];
        let r: [[f64; 2]; 3] = std::array::from_fn(|_| [rng.on(-0.9, 0.9), rng.on(-0.9, 0.9)]);
        let v: [[f64; 2]; 3] = std::array::from_fn(|_| [rng.on(-0.6, 0.6), rng.on(-0.6, 0.6)]);
        let p = std::array::from_fn(|i| [m[i] * v[i][0], m[i] * v[i][1]]);
        Ic { m, r, p }
    }

    fn translate(x: &Ic<f64>, a: [f64; 2]) -> Ic<f64> {
        Ic {
            r: x.r.map(|v| [v[0] + a[0], v[1] + a[1]]),
            ..*x
        }
    }

    fn boost(x: &Ic<f64>, u: [f64; 2]) -> Ic<f64> {
        Ic {
            p: std::array::from_fn(|i| [x.p[i][0] + x.m[i] * u[0], x.p[i][1] + x.m[i] * u[1]]),
            ..*x
        }
    }

    fn rotate(x: &Ic<f64>, theta: f64) -> Ic<f64> {
        let (s, c) = theta.sin_cos();
        let turn = |v: [f64; 2]| [c * v[0] - s * v[1], s * v[0] + c * v[1]];
        Ic {
            r: x.r.map(turn),
            p: x.p.map(turn),
            ..*x
        }
    }

    /// The similarity `r → k·r`, `p → k^{−1/2}·p`, which keeps the shape and `p/√I`'s ratios.
    fn scale(x: &Ic<f64>, k: f64) -> Ic<f64> {
        Ic {
            r: x.r.map(|v| v.map(|w| w * k)),
            p: x.p.map(|v| v.map(|w| w / k.sqrt())),
            ..*x
        }
    }

    /// Where the random ICs come from. What "2×10⁴ random ICs" means is held, and the reading of "|z| < 4"
    /// held too: the gate's own distribution is asserted meanwhile, the Inspector's Randomise measured and reported only.
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Draw {
        /// The gate's: `g₀·D(z)`, `z` uniform in `‖z‖ < 4`, `g₀` a random gauge element (scale `s₀` on `2^[−4, 4)`, any
        /// turn, either parity, offset `s₀·[−1, 1)²`, boost `s₀^{−1/2}·[−1, 1)²`), built here, not by `validation::gauge`.
        Gauge,
        /// The Inspector's Randomise, kept where `‖E(x)‖ < 4`; about 5 % of the draws fall outside and are drawn again.
        Randomise,
    }

    /// `(x_k, −y_k)` on every position and momentum: the parity half of the gauge.
    fn mirror(x: &Ic<f64>) -> Ic<f64> {
        Ic {
            r: x.r.map(|v| [v[0], -v[1]]),
            p: x.p.map(|v| [v[0], -v[1]]),
            ..*x
        }
    }

    /// One IC from `draw`, and the scale its handles' offsets and boosts are drawn in proportion to: `(s₀, s₀^{−1/2})`
    /// for [`Draw::Gauge`], the canvas's `(0.9, 0.6)` for [`Draw::Randomise`].
    fn draw_ic(rng: &mut Rng, draw: Draw) -> (Ic<f64>, [f64; 2]) {
        match draw {
            Draw::Gauge => {
                let x = decode_z(ball(rng));
                let s0 = rng.on(-4.0, 4.0).exp2();
                let theta = rng.on(-std::f64::consts::PI, std::f64::consts::PI);
                let flip = rng.next() & 1 == 1;
                let a = [rng.on(-1.0, 1.0) * s0, rng.on(-1.0, 1.0) * s0];
                let u = [rng.on(-1.0, 1.0) / s0.sqrt(), rng.on(-1.0, 1.0) / s0.sqrt()];
                let x = if flip { mirror(&x) } else { x };
                let x = boost(&translate(&scale(&rotate(&x, theta), s0), a), u);
                (x, [s0, 1.0 / s0.sqrt()])
            }
            Draw::Randomise => loop {
                let x = randomise(rng);
                if z_of(&x).iter().map(|v| v * v).sum::<f64>() < 16.0 {
                    return (x, [0.9, 0.6]);
                }
            },
        }
    }

    /// Every one of the four handles, each at the tool's button size where it has one (Rotate 15°, Scale ×1.25) and at a
    /// random size: translate by an offset of the IC's own size, boost by a velocity of its own size, rotate by any turn,
    /// scale by `2^[−2, 2)`. `move_one` replaces translate-all with a move of body 0 alone (not a gauge element), the
    /// control. Returns the worst `‖Δz‖` per handle over `n` ICs from `draw`.
    fn handles_worst(n: usize, draw: Draw, move_one: bool) -> [f64; 4] {
        let mut rng = Rng(0x5157_0021);
        let mut worst = [0.0f64; 4];
        for _ in 0..n {
            let (x, size) = draw_ic(&mut rng, draw);
            let z0 = z_of(&x);
            let a = [rng.on(-size[0], size[0]), rng.on(-size[0], size[0])];
            let moved = if move_one {
                let mut y = x;
                y.r[0] = [y.r[0][0] + a[0], y.r[0][1] + a[1]];
                y
            } else {
                translate(&x, a)
            };
            let u = [rng.on(-size[1], size[1]), rng.on(-size[1], size[1])];
            let theta = rng.on(-std::f64::consts::PI, std::f64::consts::PI);
            let k = rng.on(-2.0, 2.0).exp2();
            let images: [Vec<Ic<f64>>; 4] = [
                vec![moved],
                vec![boost(&x, u)],
                vec![rotate(&x, 15f64.to_radians()), rotate(&x, theta)],
                vec![scale(&x, 1.25), scale(&x, k)],
            ];
            for (h, list) in images.iter().enumerate() {
                for y in list {
                    let d = gap(z0, z_of(y));
                    assert!(!d.is_nan(), "a NaN ‖Δz‖ under handle {h}");
                    worst[h] = worst[h].max(d);
                }
            }
        }
        worst
    }

    const HANDLE_NAMES: [&str; 4] = ["translate-all", "boost-all", "rotate-all", "scale-all"];

    fn check_handles(n: usize, move_one: bool) {
        let worst = handles_worst(n, Draw::Gauge, move_one);
        for (w, name) in worst.iter().zip(HANDLE_NAMES) {
            assert!(
                *w <= HANDLE_BOUND,
                "{name} moves z by {w:e}, past {HANDLE_BOUND:e}"
            );
        }
    }

    /// 2×10⁴ random ICs, each handle applied, `max ‖Δz‖ ≤ 1.6×10⁻¹⁴`, asserted on the gate's own
    /// distribution (its reading of "|z| < 4" meanwhile). On the Inspector's Randomise the worst `‖Δz‖` per
    /// handle is measured and printed, held, not judged: what "random ICs" means is held.
    #[test]
    fn handles_hold_on_randomised_ics() {
        check_handles(N, false);
        let held = handles_worst(N, Draw::Randomise, false);
        for (w, name) in held.iter().zip(HANDLE_NAMES) {
            eprintln!(
            "held, not judged: Randomise, {name}: max ‖Δz‖ {w:.3e} over {N} ICs (the handle-move bound \
             {HANDLE_BOUND:e})"
        );
        }
    }

    negative_control!(
        handles_hold_on_randomised_ics,
        "moving one body, not every body, must move z past the bound",
        expected = "translate-all moves z",
        check_handles(200, true)
    );

    /// `a·b` as an exact pair `(hi, lo)`.
    fn two_prod(a: f64, b: f64) -> (f64, f64) {
        let p = a * b;
        (p, a.mul_add(b, -p))
    }

    /// `Σ` of `terms` with every rounding error carried (Neumaier), the terms themselves exact.
    fn exact_sum(terms: &[f64]) -> f64 {
        let mut s = 0.0f64;
        let mut c = 0.0f64;
        for &t in terms {
            let u = s + t;
            c += if s.abs() >= t.abs() {
                (s - u) + t
            } else {
                (t - u) + s
            };
            s = u;
        }
        s + c
    }

    /// `(Σmᵢrᵢ_x, Σmᵢrᵢ_y)` read without the reading's own rounding.
    fn com_vec(x: &Ic<f64>) -> [f64; 2] {
        [0, 1].map(|k| {
            let mut terms = Vec::with_capacity(6);
            for i in 0..3 {
                let (h, l) = two_prod(x.m[i], x.r[i][k]);
                terms.push(h);
                terms.push(l);
            }
            exact_sum(&terms)
        })
    }

    /// A `z` uniform in the ball `‖z‖ < 4`.
    fn ball(rng: &mut Rng) -> [f64; 8] {
        loop {
            let z: [f64; 8] = std::array::from_fn(|_| rng.on(-4.0, 4.0));
            if z.iter().map(|v| v * v).sum::<f64>() < 16.0 {
                return z;
            }
        }
    }

    fn decode_z(z: [f64; 8]) -> Ic<f64> {
        decode::decode::<Defaults, f64>(&Latent::new(z)).ic
    }

    /// Over `n` random `z`: the worst `‖z − E(D(z + nudge·e₀))‖` and the worst canonical CoM, the canonical
    /// state moved by `offset` on both axes before its CoM is read (0 in the test, the control's offset otherwise).
    fn trips_worst(n: usize, nudge: f64, offset: f64) -> (f64, f64) {
        let mut rng = Rng(0x5157_0022);
        let (mut trip, mut com) = (0.0f64, 0.0f64);
        for _ in 0..n {
            let z = ball(&mut rng);
            let mut zn = z;
            zn[0] += nudge;
            let x = decode_z(zn);
            let d = gap(z, z_of(&x));
            let c = translate(&canonicalise(&x).ic, [offset, offset]);
            let r = com_vec(&c);
            let norm = r[0].hypot(r[1]);
            assert!(!d.is_nan() && !norm.is_nan(), "a NaN at {z:?}");
            trip = trip.max(d);
            com = com.max(norm);
        }
        (trip, com)
    }

    fn check_trips(n: usize, nudge: f64, offset: f64) {
        let (trip, com) = trips_worst(n, nudge, offset);
        assert!(
            trip <= TRIP_BOUND,
            "a round trip of {trip:e}, past {TRIP_BOUND:e}"
        );
        assert!(
            com <= COM_BOUND,
            "a canonical CoM {com:e} from the origin, past {COM_BOUND:e}"
        );
    }

    /// 2×10⁴ random `z`, `‖z‖ < 4`: `max ‖z − E(D(z))‖ ≤ 1.2×10⁻¹³`, canonical CoM ≤ 1.7×10⁻¹⁶.
    #[test]
    fn round_trip_and_canonical_com() {
        check_trips(N, 0.0, 0.0);
    }

    negative_control!(
        round_trip_and_canonical_com,
        "z nudged by 10⁻¹² before the decode must fail the round trip",
        expected = "a round trip of",
        check_trips(200, 1e-12, 0.0)
    );

    negative_control!(
        round_trip_com_control,
        "the canonical state moved by 2⁻⁵⁰ must fail the CoM bound",
        expected = "a canonical CoM",
        check_trips(200, 0.0, (-50f64).exp2())
    );

    /// The `inspector-roundtrip` control's CoM, `‖Σmᵢ(rᵢ + shift)‖` of `C(D(z))` with `shift` added to every coordinate:
    /// the gate's reading of it equals this file's reading of the `+shift` state (each coordinate's own rounding
    /// included), relative `10⁻¹²`, on every `z`, and on most `z` is told apart from the `−shift` state's by more than
    /// that.
    fn check_shift(sign: f64) {
        let shift = (-50f64).exp2();
        let mut rng = Rng(0x5157_5f17);
        let mut apart = 0;
        for _ in 0..200 {
            let z = ball(&mut rng);
            let c = canonicalise(&decode_z(z)).ic;
            let read = |s: f64| {
                let y = Ic {
                    r: c.r.map(|v| v.map(|w| w + s)),
                    ..c
                };
                let r = com_vec(&y);
                r[0].hypot(r[1])
            };
            let (want, other) = (read(sign * shift), read(-sign * shift));
            let got = round_trip(z, EncodeKind::Defaults, shift).1;
            assert!(
                (got - want).abs() <= 1e-12 * want,
                "the shifted CoM reads {got:e}, not the +shift state's {want:e}"
            );
            if (want - other).abs() > 1e-12 * want {
                apart += 1;
            }
        }
        assert!(
            apart >= 100,
            "the two signs are told apart on {apart} of 200"
        );
    }

    #[test]
    fn shift_is_added() {
        check_shift(1.0);
    }

    negative_control!(
        shift_is_added,
        "the opposite shift's CoM must not match",
        expected = "not the +shift state's",
        check_shift(-1.0)
    );
}

/// The inspector-handles gate on shape families, gauge elements and readings.
mod shape_handles {
    use std::f64::consts::PI;
    use std::path::{Path, PathBuf};

    use kernel::decode::{self, mass, Ic, Latent};
    use kernel::encode::encode;
    use kernel::generated::links::{Defaults, Link, Selection};
    use kernel::shape::shape;
    use validation::decode_f32_eps::SplitMix;
    use validation::gate::{self, GateConfig, Verdict};
    use validation::inspector::{
        randomise_ic, randomise_moves, randomise_seed, randomise_worst, HandlesInput,
        InspectorHandlesGate, Leak, RandomiseArm, RandomiseSeed, COLLINEAR_TOL, EQUATOR_BOUND,
        HANDLES, MOVES, POLE_BOUND,
    };
    use validation::negative_control;

    /// The handle-move bound, which the Randomise arm never loosens.
    const HANDLE_BOUND: f64 = 1.6e-14;
    /// The retired bounded β links' clamp, `ε_z`: the periodic link has none, which the image test's control reads.
    const EPS_Z: f64 = 1e-6;
    /// The draws of each shape family per seed, the gate's own count.
    const N_SHAPES: usize = 2000;

    /// SplitMix64, this file's own generator.
    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        }

        /// Uniform on `[lo, hi)`.
        fn on(&mut self, lo: f64, hi: f64) -> f64 {
            lo + (hi - lo) * ((self.next() >> 11) as f64 * (-53f64).exp2())
        }
    }

    /// `g·x` for `g = (a, u, θ, s, Π)`: `rᵢ' = s·R(θ)·Π·rᵢ + a`, `pᵢ' = s^{−1/2}·R(θ)·Π·pᵢ + mᵢu` (dd_encode §3.3).
    fn act(x: &Ic<f64>, a: [f64; 2], u: [f64; 2], theta: f64, s: f64, mirror: bool) -> Ic<f64> {
        let (sin, cos) = theta.sin_cos();
        let turn = |v: [f64; 2]| {
            let y = if mirror { -v[1] } else { v[1] };
            [cos * v[0] - sin * y, sin * v[0] + cos * y]
        };
        Ic {
            m: x.m,
            r: x.r.map(|v| {
                let t = turn(v);
                [s * t[0] + a[0], s * t[1] + a[1]]
            }),
            p: std::array::from_fn(|i| {
                let t = turn(x.p[i]);
                [
                    t[0] / s.sqrt() + x.m[i] * u[0],
                    t[1] / s.sqrt() + x.m[i] * u[1],
                ]
            }),
        }
    }

    /// A random gauge element of the two families: scale `2^[−4, 4)`, any turn, either parity,
    /// offset and boost on `[−2, 2)²`. Returns the image and whether it mirrored.
    fn gauge(rng: &mut Rng, x: &Ic<f64>) -> (Ic<f64>, bool) {
        let s = rng.on(-4.0, 4.0).exp2();
        let theta = rng.on(-PI, PI);
        let mirror = rng.next() & 1 == 1;
        let a = [rng.on(-2.0, 2.0), rng.on(-2.0, 2.0)];
        let u = [rng.on(-2.0, 2.0), rng.on(-2.0, 2.0)];
        (act(x, a, u, theta, s, mirror), mirror)
    }

    /// A gauge element that keeps a state on the `x`-axis there exactly: no turn, an offset along `x` only; scale, parity
    /// and boost as [`gauge`]'s. `C` of a collinear state through it has `λ̃_y` exactly `±0`.
    fn axis_gauge(rng: &mut Rng, x: &Ic<f64>) -> Ic<f64> {
        let s = rng.on(-4.0, 4.0).exp2();
        let mirror = rng.next() & 1 == 1;
        let a = [rng.on(-2.0, 2.0), 0.0];
        let u = [rng.on(-2.0, 2.0), rng.on(-2.0, 2.0)];
        act(x, a, u, 0.0, s, mirror)
    }

    /// `π̂`, π's nearest f64 (dd_decoder §3.2's image of π at f64).
    const PI_HAT: f64 = PI;

    /// `z_β`'s two collinear images: the β link's inverse of `β = 0` (`λ̃` along `+x`) and of `β = π̂` (along `−x`).
    fn beta_images() -> [f64; 2] {
        type BetaLink = <Defaults as Selection>::BetaLink;
        [0.0, PI_HAT].map(|b| BetaLink::inverse([b])[0])
    }

    /// What this file reads off the two families.
    struct Measured {
        /// The equilateral states' `|w − w_in|` on `C(x)`, `w_in` the input's own orientation.
        pole: Vec<f64>,
        /// The equilateral states' `|w − 1|` on `C(x)`: L⁻ read against `+1` (the control's reading).
        pole_plus: Vec<f64>,
        /// How many equilateral states the gauge mirrored; how many of those read `w = −1` before `C` (L⁻); and how many
        /// of those still read `w = −1` on `C(x)`.
        mirrored: [usize; 3],
        /// The collinear states' `|w|` on `C(x)`.
        equator: Vec<f64>,
        /// The collinear states' `|w|` on `D(E(x))`.
        equator_back: Vec<f64>,
        /// `[equilateral, collinear, collinear on the axis]`: how many set `lookup_clamped`'s β bit.
        bit: [usize; 3],
        /// `[equilateral, collinear, collinear on the axis]`: how many have `z_β` bit for bit at one of its images.
        image: [usize; 3],
        /// `[equilateral, collinear, collinear on the axis]`: how many have `λ̃_y` exactly `±0` on `C(x)`, and how many of
        /// those have `z_β` at an image.
        exact: [[usize; 2]; 3],
        /// The axis family's `z_β` at the image of `β = 0`, and of `β = π̂`.
        sides: [usize; 2],
        /// The collinear states' `|λ̃_y|` on `C(x)` where it is not `±0`.
        line: Vec<f64>,
    }

    /// The two families from `seed`, `n` of each: the equal-mass unit equilateral triangle (L⁺; the gauge's parity gives
    /// L⁻), and three bodies on the `x`-axis at `[−1, 1)` with masses from `z_μ` on `[−4, 4)²`, body 2 raised by `lift`
    /// off the line; each at rest, then through a random gauge element; and the collinear state again through a gauge
    /// element that keeps it on the axis ([`axis_gauge`]). `nudge` moves each `z_β` one ulp before it is compared.
    fn measure(seed: u64, n: usize, lift: f64, nudge: bool) -> Measured {
        let mut rng = Rng(seed);
        // The axis family draws from its own stream, so the two random-gauge families are the draws they were.
        let mut axis_rng = Rng(seed ^ 0xA715_0000_0000);
        let images = beta_images();
        let equal = mass::decode::<Defaults, f64>([0.0, 0.0]).m;
        let mut out = Measured {
            pole: Vec::new(),
            pole_plus: Vec::new(),
            mirrored: [0; 3],
            equator: Vec::new(),
            equator_back: Vec::new(),
            bit: [0; 3],
            image: [0; 3],
            exact: [[0; 2]; 3],
            sides: [0; 2],
            line: Vec::new(),
        };
        for _ in 0..n {
            let tri = Ic {
                m: equal,
                r: [[0.0, 0.0], [1.0, 0.0], [0.5, 3f64.sqrt() / 2.0]],
                p: [[0.0; 2]; 3],
            };
            let z_mu = [rng.on(-4.0, 4.0), rng.on(-4.0, 4.0)];
            let t: [f64; 3] = std::array::from_fn(|_| rng.on(-1.0, 1.0));
            let line = Ic {
                m: mass::decode::<Defaults, f64>(z_mu).m,
                r: [[t[0], 0.0], [t[1], 0.0], [t[2], lift]],
                p: [[0.0; 2]; 3],
            };
            for (k, x0) in [tri, line, line].iter().enumerate() {
                let (x, mirrored) = if k == 2 {
                    (axis_gauge(&mut axis_rng, x0), false)
                } else {
                    gauge(&mut rng, x0)
                };
                let e = encode::<Defaults, f64>(&x);
                let c = e.canonical.ic;
                let w = shape(c.r, c.m)[2];
                if k == 0 {
                    let raw = shape(x.r, x.m)[2];
                    out.pole.push((w - raw.signum()).abs());
                    out.pole_plus.push((w - 1.0).abs());
                    if mirrored {
                        out.mirrored[0] += 1;
                        let lower = (raw + 1.0).abs() < 1e-12;
                        out.mirrored[1] += usize::from(lower);
                        out.mirrored[2] += usize::from(lower && (w + 1.0).abs() < 1e-12);
                    }
                } else if k == 1 {
                    out.equator.push(w.abs());
                    let back = decode::decode::<Defaults, f64>(&Latent::new(e.z.z)).ic;
                    out.equator_back.push(shape(back.r, back.m)[2].abs());
                }
                let mut z_beta = e.z.z[1];
                if nudge {
                    z_beta = f64::from_bits(z_beta.to_bits() + 1);
                }
                let at = images.iter().position(|i| i.to_bits() == z_beta.to_bits());
                out.bit[k] += usize::from(e.report.clamped_controls & 0b10 != 0);
                out.image[k] += usize::from(at.is_some());
                let lambda_y = e.canonical.lambda_t_y;
                if lambda_y == 0.0 {
                    out.exact[k][0] += 1;
                    out.exact[k][1] += usize::from(at.is_some());
                } else if k == 1 {
                    out.line.push(lambda_y.abs());
                }
                if let (2, Some(side)) = (k, at) {
                    out.sides[side] += 1;
                }
            }
        }
        out
    }

    fn max(v: &[f64]) -> f64 {
        v.iter().fold(0.0f64, |a, &b| {
            assert!(!b.is_nan(), "a NaN reading");
            a.max(b)
        })
    }

    /// This file's seeds for the shape families.
    const SEEDS: [u64; 3] = [0x5157_0501, 0x5157_0502, 0x5157_0503];

    // ── The bit-for-bit check ───────────────────────────────────────────────────────────────────────────────────────

    /// The images are the periodic link's inverse of the two collinear angles, `β − π/2` at `β = 0` and `β = π̂` (`image`
    /// is that map), to a few ulps; and the link clamps nothing: an angle inside the retired links' band, `π·ε_z/4` from
    /// either end, has its own `z_β`, `π·ε_z/4` from the image, not the image's (the retired clamp gave the whole band one
    /// value).
    fn check_beta_images(image: fn(f64) -> f64) {
        type BetaLink = <Defaults as Selection>::BetaLink;
        let got = beta_images();
        for (g, b) in got.iter().zip([0.0, PI_HAT]) {
            let w = image(b);
            assert!(
                (g - w).abs() <= 1e-15 * w.abs().max(1.0),
                "an image {g:e} is not the link's inverse at β = {b}, {w:e}"
            );
        }
        let band = PI * EPS_Z / 4.0;
        for (inside, edge) in [(band, got[0]), (PI_HAT - band, got[1])] {
            let z = BetaLink::inverse([inside])[0];
            let apart = (z - edge).abs();
            assert!(
                (apart - band).abs() <= 1e-9 * band,
                "β = {inside:e}, inside the retired band, is {apart:e} from the image, not π·ε_z/4"
            );
        }
    }

    #[test]
    fn beta_images_are_the_links() {
        check_beta_images(|b| b - PI / 2.0);
    }

    negative_control!(
        beta_images_are_the_links,
        "the retired sigmoid link's clamp image, logit at ε_z and 1 − ε_z, must not match",
        expected = "is not the link's inverse at β",
        check_beta_images(|b| {
            let s = (b / PI).clamp(EPS_Z, 1.0 - EPS_Z);
            (s / (1.0 - s)).ln()
        })
    );

    /// On the decoder without `β`'s clamp: no state of either family sets `lookup_clamped`'s `β` bit; every
    /// collinear state whose `C(x)` has `λ̃_y` exactly `±0` has its `z_β` at an image, bit for bit, the axis family's
    /// every state among them, with both images reached; no equilateral state's `z_β` is at an image.
    fn check_bits(nudge: bool) {
        for seed in SEEDS {
            let m = measure(seed, N_SHAPES, 0.0, nudge);
            eprintln!(
            "seed {seed:#x}: λ̃_y exactly ±0 on C(x) in {} of {N_SHAPES} collinear states in a random gauge, {} of \
             {N_SHAPES} on the axis (at β = 0: {}, at π̂: {})",
            m.exact[1][0], m.exact[2][0], m.sides[0], m.sides[1]
        );
            assert_eq!(m.bit, [0; 3], "a state sets lookup_clamped's β bit");
            assert_eq!(
                m.exact[2][0], N_SHAPES,
                "an axis state's λ̃_y is not exactly ±0, so it is not judged bit for bit"
            );
            for k in [1, 2] {
                assert_eq!(
                    m.exact[k][1], m.exact[k][0],
                    "a collinear z_β not at its image, bit for bit"
                );
            }
            assert!(
                m.sides[0] > 0 && m.sides[1] > 0,
                "the axis family does not reach both images: {:?}",
                m.sides
            );
            assert_eq!(m.image[0], 0, "an equilateral z_β at a collinear image");
        }
    }

    #[test]
    fn beta_bit_for_bit() {
        check_bits(false);
    }

    negative_control!(
        beta_bit_for_bit,
        "z_β one ulp off its image must fail the bit-for-bit check",
        expected = "a collinear z_β not at its image",
        check_bits(true)
    );

    /// The bit check tells collinear from not: body 2 raised `lift` off the line leaves every axis state off the images,
    /// its `λ̃_y` not `±0` (the optional control).
    fn check_leaves_images(lift: f64) {
        let m = measure(SEEDS[0], N_SHAPES, lift, false);
        assert!(
        m.exact[2][0] == 0 && m.image[2] == 0 && m.image[1] == 0,
        "a state {lift:e} off the line is still at an image: λ̃_y = ±0 in {}, image in {} of {N_SHAPES}",
        m.exact[2][0],
        m.image[2]
    );
    }

    #[test]
    fn beta_off_line_leaves_images() {
        check_leaves_images(1e-2);
    }

    negative_control!(
        beta_off_line_leaves_images,
        "a state on the line must still be at its image",
        expected = "off the line is still at an image",
        check_leaves_images(0.0)
    );

    // ── The pole and the equator, on C(x) ───────────────────────────────────────────────────────────────────────────

    /// The equal-mass equilateral family's `max |w − w_in|`, read on `C(x)`, `w_in` the input's own
    /// orientation, within the proposed pole bound; both L⁺ and L⁻ drawn, the mirrored ones at `w = −1` before `C` and on
    /// `C(x)`, which keeps the sign. `own` false is the control's reading, every input against `+1`.
    fn check_pole(own: bool) {
        for seed in SEEDS {
            let m = measure(seed, N_SHAPES, 0.0, false);
            assert!(
                m.mirrored[0] > N_SHAPES * 2 / 5
                    && m.mirrored[0] < N_SHAPES * 3 / 5
                    && m.mirrored[1] == m.mirrored[0],
                "L⁺ and L⁻ are not both drawn: {:?} of {N_SHAPES}",
                m.mirrored
            );
            assert_eq!(
                m.mirrored[2], m.mirrored[1],
                "C does not keep an L⁻ input at w = −1"
            );
            let w = max(if own { &m.pole } else { &m.pole_plus });
            assert!(
                w <= POLE_BOUND,
                "the pole's |w − w_in| reaches {w:e}, past {POLE_BOUND:e}"
            );
        }
    }

    #[test]
    fn pole_on_canonical_state() {
        check_pole(true);
    }

    negative_control!(
        pole_on_canonical_state,
        "L⁻ read against w = +1, where the retired mirror step put it, must fail",
        expected = "the pole's |w − w_in| reaches",
        check_pole(false)
    );

    /// The collinear family's `max |w|`, read on `C(x)`, within the proposed equator bound,
    /// the states `ulps` ulps of 1 off the line (0 in the test). `D(E(x))`'s `|w|` is reported, not judged. *Was:*
    /// `D(E(x))`'s `|w|` held to the retired clamp's image, `sin(π·ε_z)`, and read against the bound as the control; with
    /// no clamp on `β` it is rounding, like `C(x)`'s, and controls nothing.
    fn check_equator(ulps: u32) {
        for seed in SEEDS {
            let m = measure(seed, N_SHAPES, f64::from(ulps) * f64::EPSILON, false);
            eprintln!(
                "seed {seed:#x}: |w| on C(x) max {:.3e}; on D(E(x)), reported: max {:.3e}",
                max(&m.equator),
                max(&m.equator_back)
            );
            let w = max(&m.equator);
            assert!(
                w <= EQUATOR_BOUND,
                "the equator's |w| reaches {w:e}, past {EQUATOR_BOUND:e}"
            );
        }
    }

    #[test]
    fn equator_on_canonical_state() {
        check_equator(0);
    }

    negative_control!(
        equator_on_canonical_state,
        "collinear states 1000 ulps of 1 off the line must fail the equator's bound",
        expected = "the equator's |w| reaches",
        check_equator(1000)
    );

    /// The collinear family moved `ulps` ulps of 1 off the line (body 2's `y`, before the gauge) sets no `β`
    /// bit, `β` having no clamp, while `|w|` on `C(x)` catches it, several times the bound. *Was:* the lifted states kept
    /// `z_β` at its clamp image with its bit set.
    fn check_in_band(ulps: u32) {
        let m = measure(SEEDS[1], N_SHAPES, f64::from(ulps) * f64::EPSILON, false);
        assert_eq!(m.bit, [0; 3], "a lifted state sets lookup_clamped's β bit");
        let w = max(&m.equator);
        assert!(
            w > 4.0 * EQUATOR_BOUND,
            "{ulps} ulps off the line is not caught by |w|: max {w:e} against {EQUATOR_BOUND:e}"
        );
    }

    #[test]
    fn off_line_caught_by_w() {
        check_in_band(1000);
    }

    negative_control!(
        off_line_caught_by_w,
        "a state on the line must not be caught",
        expected = "off the line is not caught by |w|",
        check_in_band(0)
    );

    /// Each proposed shape bound passes its measurement over this file's own draws, and sits on it, at
    /// most 4× its worst, so the bound can fire; a bound one ulp below the measurement fails. The pole's measure is
    /// `|w − w_in|` (was `|w − 1|`).
    fn check_bounds(pole_bound: f64, equator_bound: f64) {
        let (mut pole, mut equator) = (0.0f64, 0.0f64);
        for seed in SEEDS {
            let m = measure(seed, N_SHAPES, 0.0, false);
            pole = pole.max(max(&m.pole));
            equator = equator.max(max(&m.equator));
        }
        eprintln!("this file's worst: |w − w_in| {pole:e}, |w| {equator:e}");
        assert!(
        pole > 0.0 && pole <= pole_bound && equator <= equator_bound,
        "a shape bound below its measurement: |w − w_in| {pole:e} against {pole_bound:e}, |w| {equator:e} against \
         {equator_bound:e}"
    );
        assert!(
        pole_bound <= 4.0 * pole && equator_bound <= 4.0 * equator,
        "a shape bound not from its measurement: |w − w_in| {pole:e} against {pole_bound:e}, |w| {equator:e} against \
         {equator_bound:e}"
    );
    }

    #[test]
    fn shape_bounds_from_measurement() {
        check_bounds(POLE_BOUND, EQUATOR_BOUND);
    }

    negative_control!(
        shape_bounds_from_measurement,
        "the pole's bound one ulp below 2⁻⁵², the measured worst, must fail",
        expected = "a shape bound below its measurement",
        check_bounds(f64::from_bits(f64::EPSILON.to_bits() - 1), EQUATOR_BOUND)
    );

    /// The collinear tolerance: every collinear state in a random gauge whose `C(x)` has `λ̃_y` not `±0`,
    /// the members not judged bit for bit, has `|λ̃_y|` within `tol` (the gate's, proposed from its own measurement).
    fn check_collinear_tolerance(tol: fn(f64) -> f64) {
        let mut worst = 0.0f64;
        let mut members = 0;
        for seed in SEEDS {
            let m = measure(seed, N_SHAPES, 0.0, false);
            worst = worst.max(max(&m.line));
            members += m.line.len();
        }
        eprintln!(
            "this file's worst |λ̃_y| on C(x) over {members} collinear states not at ±0: {worst:e}"
        );
        assert!(members > 0, "no collinear state is judged by the tolerance");
        let tol = tol(worst);
        assert!(
            worst <= tol,
            "a collinear |λ̃_y| on C(x) reaches {worst:e}, past the collinear tolerance {tol:e}"
        );
    }

    #[test]
    fn collinear_tolerance() {
        check_collinear_tolerance(|_| COLLINEAR_TOL);
    }

    negative_control!(
        collinear_tolerance,
        "a tolerance one ulp below the measured worst must fail",
        expected = "past the collinear tolerance",
        check_collinear_tolerance(|worst| f64::from_bits(worst.to_bits() - 1))
    );

    // ── The Randomise arm ──────────────────────────────────────────────────────────────────────────────

    /// A wrong Randomise, the control's: positions on `±1.0`, not `±0.9`.
    #[cfg(feature = "controls")]
    fn wide_randomise(rng: &mut SplitMix) -> Ic<f64> {
        let mut x = randomise_ic(rng);
        x.r = x.r.map(|v| v.map(|c| c / 0.9));
        x
    }

    /// The Randomise draw is the arm's distribution: `Σmᵢ = 1`, each ratio `mᵢ/mⱼ` inside `[0.4/1.8, 1.8/0.4]` and
    /// reaching near its ends; positions uniform on `±0.9` and velocities `pᵢ/mᵢ` on `±0.6`, each inside its range,
    /// reaching its ends, with the uniform's mean 0 and variance `a²/3`, to five standard errors.
    fn check_distribution(draw: fn(&mut SplitMix) -> Ic<f64>) {
        const N: usize = 20_000;
        let mut rng = SplitMix::new(0x5157_0193);
        let (mut pos, mut vel, mut ratio) = (Vec::new(), Vec::new(), Vec::new());
        for _ in 0..N {
            let x = draw(&mut rng);
            assert!(
                (x.m.iter().sum::<f64>() - 1.0).abs() <= 2.0 * f64::EPSILON,
                "the masses are not normalised: {:?}",
                x.m
            );
            for i in 0..3 {
                ratio.push(x.m[i] / x.m[(i + 1) % 3]);
                for k in 0..2 {
                    pos.push(x.r[i][k]);
                    vel.push(x.p[i][k] / x.m[i]);
                }
            }
        }
        let (lo, hi) = (0.4 / 1.8, 1.8 / 0.4);
        let (rmin, rmax) = ratio
            .iter()
            .fold((f64::INFINITY, 0.0f64), |(a, b), &r| (a.min(r), b.max(r)));
        assert!(
            rmin >= lo * (1.0 - 1e-12) && rmax <= hi * (1.0 + 1e-12),
            "a mass ratio outside [0.4/1.8, 1.8/0.4]: {rmin} to {rmax}"
        );
        assert!(
            rmin < 1.1 * lo && rmax > 0.9 * hi,
            "the mass ratios do not reach their ends: {rmin} to {rmax}"
        );
        for (v, a, word) in [(&pos, 0.9, "positions"), (&vel, 0.6, "velocities")] {
            let n = v.len() as f64;
            let (vmin, vmax) = v
                .iter()
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(p, q), &c| {
                    (p.min(c), q.max(c))
                });
            assert!(
                vmin >= -a * (1.0 + 1e-12) && vmax <= a * (1.0 + 1e-12),
                "{word} outside ±{a}: {vmin} to {vmax}"
            );
            assert!(
                vmin < -0.99 * a && vmax > 0.99 * a,
                "{word} do not reach ±{a}: {vmin} to {vmax}"
            );
            let mean = v.iter().sum::<f64>() / n;
            let var = v.iter().map(|c| c * c).sum::<f64>() / n;
            let (want, se_mean, se_var) = (
                a * a / 3.0,
                (a * a / 3.0 / n).sqrt(),
                (4.0 * a.powi(4) / 45.0 / n).sqrt(),
            );
            assert!(
                mean.abs() <= 5.0 * se_mean && (var - want).abs() <= 5.0 * se_var,
                "{word} not uniform on ±{a}: mean {mean:e}, variance {var} against {want}"
            );
        }
    }

    #[test]
    fn randomise_distribution() {
        check_distribution(randomise_ic);
    }

    negative_control!(
        randomise_distribution,
        "positions drawn on ±1.0 must fail",
        expected = "positions outside ±0.9",
        check_distribution(wide_randomise)
    );

    /// `‖a − b‖` on the latent space, this file's own: Euclidean, with `z_β`'s difference (component 1) taken on the
    /// circle, the nearest of the differences `2πk` apart, `z_β` being a periodic angle now.
    fn circle_norm(a: [f64; 8], b: [f64; 8]) -> f64 {
        let mut sum = 0.0;
        for k in 0..8 {
            let mut d = a[k] - b[k];
            if k == 1 {
                d = d.rem_euclid(2.0 * PI);
                d = d.min(2.0 * PI - d);
            }
            sum += d * d;
        }
        sum.sqrt()
    }

    /// `‖E(y) − E(x)‖`.
    fn gap(x: &Ic<f64>, y: &Ic<f64>) -> f64 {
        circle_norm(
            encode::<Defaults, f64>(x).z.z,
            encode::<Defaults, f64>(y).z.z,
        )
    }

    /// The arm's measurement is re-drawn here from the same stream, each of the six moves is the handle it
    /// names (only its own component off the identity, the buttons at 15° and ×1.25), each `‖Δz‖` is `‖E(h·x) − E(x)‖`
    /// read by this file's own gauge action (to `10⁻¹³`, the actions' roundings apart), the in-ball flag is
    /// `‖E(x)‖ < 4` (the norm with `z_β` on the circle), and the reported worst, over all the draws and over the in-ball subset, is this file's maximum.
    fn check_arm_measures(leak: Leak) {
        const ICS: u32 = 400;
        for seed in [1u64, 7] {
            let arm: RandomiseSeed = randomise_seed(seed, ICS, 4.0, 4.0, leak);
            assert_eq!(arm.gaps.len(), ICS as usize, "the draws' count");
            let mut rng = SplitMix::new(seed);
            let mut mine = vec![[0.0f64; 6]; ICS as usize];
            for (j, row) in mine.iter_mut().enumerate() {
                let x = randomise_ic(&mut rng);
                let g = randomise_moves(&mut rng, 4.0);
                let id = |k: usize| {
                    let mut f = [false; 5];
                    f[0] = g[k].a != [0.0; 2];
                    f[1] = g[k].u != [0.0; 2];
                    f[2] = g[k].theta != 0.0;
                    f[3] = g[k].s != 1.0;
                    f[4] = g[k].mirror;
                    f
                };
                let own = [0, 1, 2, 2, 3, 3];
                for k in 0..6 {
                    let f = id(k);
                    assert!(
                        (0..5).all(|c| f[c] == (c == own[k])),
                        "move {k}, {}, is not its own handle: {:?}",
                        MOVES[k],
                        g[k]
                    );
                }
                assert!(
                    (g[3].theta - PI / 12.0).abs() <= f64::EPSILON && g[5].s == 1.25,
                    "the buttons are not 15° and ×1.25"
                );
                let images = [
                    act(&x, g[0].a, [0.0; 2], 0.0, 1.0, false),
                    act(&x, [0.0; 2], g[1].u, 0.0, 1.0, false),
                    act(&x, [0.0; 2], [0.0; 2], g[2].theta, 1.0, false),
                    act(&x, [0.0; 2], [0.0; 2], g[3].theta, 1.0, false),
                    act(&x, [0.0; 2], [0.0; 2], 0.0, g[4].s, false),
                    act(&x, [0.0; 2], [0.0; 2], 0.0, g[5].s, false),
                ];
                for (k, y) in images.iter().enumerate() {
                    row[k] = gap(&x, y);
                }
                let z = encode::<Defaults, f64>(&x).z.z;
                let inside = circle_norm(z, [0.0; 8]) < 4.0;
                assert_eq!(arm.in_ball[j], inside, "draw {j}'s in-ball flag");
                for k in 0..6 {
                    assert!(
                        (arm.gaps[j][k] - row[k]).abs() <= 1e-13,
                        "draw {j}, {}: the arm's ‖Δz‖ {:e} is not ‖E(h·x) − E(x)‖, {:e}",
                        MOVES[k],
                        arm.gaps[j][k],
                        row[k]
                    );
                }
            }
            for k in 0..6 {
                for ball_only in [false, true] {
                    let want = arm
                        .gaps
                        .iter()
                        .zip(&arm.in_ball)
                        .filter(|(_, &b)| b || !ball_only)
                        .fold(0.0f64, |a, (g, _)| a.max(g[k]));
                    let count = arm.in_ball.iter().filter(|&&b| b || !ball_only).count();
                    assert_eq!(
                        randomise_worst(&arm, k, ball_only),
                        (want, count),
                        "{}'s reported worst (in the ball only: {ball_only})",
                        MOVES[k]
                    );
                }
            }
        }
    }

    #[test]
    fn randomise_arm_measures() {
        check_arm_measures(Leak::None);
    }

    negative_control!(
        randomise_arm_measures,
        "an arm measured with C's rotation dropped is not ‖E(h·x) − E(x)‖",
        expected = "is not ‖E(h·x) − E(x)‖",
        check_arm_measures(Leak::Rotate)
    );

    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    fn handles(leak: Leak, arm: Option<RandomiseArm>) -> HandlesInput {
        HandlesInput {
            description: "qa".to_owned(),
            seed: 9,
            ics: 1000,
            radius: 4.0,
            span: 1.0,
            octaves: 4.0,
            leak,
            randomise: arm,
        }
    }

    /// The gate's threshold is 1.6×10⁻¹⁴ from `gate.json`; the shipped input runs the arm unfed; an arm
    /// whose worst is past 1.6×10⁻¹⁴ leaves the gate's verdict and its judged lines as they are without it, a pass; and
    /// it does not rescue a handle-move failure (a rotation leak). `fed` is the control's.
    fn check_never_loosens(fed: bool) {
        let config: GateConfig =
            gate::config(&root(), HANDLES).expect("the handles gate's gate.json");
        assert_eq!(
            config.threshold.value, HANDLE_BOUND,
            "the gate's threshold is not 1.6×10⁻¹⁴"
        );
        let shipped: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(root().join("fixtures/gates/inspector-handles/random.json"))
                .expect("random.json"),
        )
        .expect("random.json parses");
        assert!(
            shipped["randomise"]["fed"] == false && shipped["expected"] == "pass",
            "the shipped input feeds the arm into the gate's verdict"
        );
        let arm = RandomiseArm {
            seeds: vec![4, 6],
            ics: 2000,
            fed,
        };
        let arm_worst = arm
            .seeds
            .iter()
            .map(|&s| randomise_seed(s, arm.ics, 4.0, 4.0, Leak::None))
            .flat_map(|s| (0..6).map(move |k| randomise_worst(&s, k, false).0))
            .fold(0.0f64, f64::max);
        assert!(
            arm_worst > HANDLE_BOUND,
            "the arm's worst, {arm_worst:e}, cannot test the separation"
        );
        let judge =
            |i: &HandlesInput| InspectorHandlesGate::judge(&config, "qa", i).expect("judged");
        let without = judge(&handles(Leak::None, None));
        let with = judge(&handles(Leak::None, Some(arm.clone())));
        assert_eq!(without.verdict, Verdict::Pass, "the gate's arm fails");
        assert_eq!(
            with.verdict,
            Verdict::Pass,
            "the gate's verdict reads the Randomise arm"
        );
        assert_eq!(
            with.negative_results[..4],
            without.negative_results[..4],
            "the Randomise arm moves the gate's judged lines"
        );
        assert_eq!(
            with.threshold.value, HANDLE_BOUND,
            "the judged threshold moved"
        );
        let leak = judge(&handles(Leak::Rotate, Some(arm)));
        assert_eq!(
            leak.verdict,
            Verdict::Fail,
            "the Randomise arm rescues a failing handle-move arm"
        );
    }

    #[test]
    fn randomise_never_loosens() {
        check_never_loosens(false);
    }

    negative_control!(
        randomise_never_loosens,
        "the arm's maximum fed into the gate's verdict must fail it",
        expected = "the gate's verdict reads the Randomise arm",
        check_never_loosens(true)
    );

    /// The report: for each of the six moves, the gate prints the arm's maximum over all the draws and, beside it,
    /// over the in-ball subset, each equal to this file's own maximum over the arm's draws (a seed reported alone, and
    /// both seeds together).
    fn check_report(swap: bool) {
        let config: GateConfig =
            gate::config(&root(), HANDLES).expect("the handles gate's gate.json");
        let arm = RandomiseArm {
            seeds: vec![2, 3],
            ics: 500,
            fed: false,
        };
        let seeds: Vec<RandomiseSeed> = arm
            .seeds
            .iter()
            .map(|&s| randomise_seed(s, arm.ics, 4.0, 4.0, Leak::None))
            .collect();
        let report = InspectorHandlesGate::judge(&config, "qa", &handles(Leak::None, Some(arm)))
            .expect("judged");
        for (k, word) in MOVES.iter().enumerate() {
            let worst = |ball: bool| {
                seeds
                    .iter()
                    .map(|s| randomise_worst(s, k, ball).0)
                    .fold(0.0f64, f64::max)
            };
            let (all, inside) = if swap {
                (worst(true), worst(false))
            } else {
                (worst(false), worst(true))
            };
            let line = report
                .scatter
                .iter()
                .find(|l| l.contains(&format!("reported: {word}:")))
                .unwrap_or_else(|| panic!("no Randomise line for {word}"));
            let at = line.find("in the ball").expect("no in-ball part");
            let (head, tail) = line.split_at(at);
            assert!(
            head.contains(&format!("max ‖Δz‖ {all:.3e} over 1000 draws"))
                && tail.contains(&format!("max {inside:.3e} (by seed")),
            "{word}: the reported maxima are not the arm's, all {all:.3e}, in the ball {inside:.3e}: {line}"
        );
        }
    }

    #[test]
    fn randomise_report() {
        check_report(false);
    }

    negative_control!(
        randomise_report,
        "the two populations swapped must not match the report",
        expected = "the reported maxima are not the arm's",
        check_report(true)
    );
}

/// The handles arm reports its max until a bound is recorded, then gates at it.
mod handles_through_the_runner {
    use std::path::{Path, PathBuf};

    use serde_json::{json, Value};
    use validation::gate;
    use validation::negative_control;

    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    /// Runs `inspector-handles` on a scratch root named `tag`: the committed `gate.json` with `randomise_bound.value` set
    /// to `bound`, and one input with the Randomise arm, expecting `expected`. Returns the runner's result.
    fn run_with(tag: &str, bound: Value, expected: &str) -> Result<(), String> {
        let copy = validation::kept_path!(format!("qa_m2_50_fix_{tag}"));
        let _ = std::fs::remove_dir_all(&copy);
        let dir = copy.join("fixtures/gates/inspector-handles");
        std::fs::create_dir_all(&dir).unwrap();
        let committed = root().join("fixtures/gates/inspector-handles/gate.json");
        let mut config: Value =
            serde_json::from_str(&std::fs::read_to_string(committed).unwrap()).unwrap();
        assert_eq!(
            config["randomise_bound"]["requirement"], "REQ-VAL-121",
            "the committed gate.json names no randomise bound for the Randomise arm"
        );
        config["randomise_bound"]["value"] = bound;
        config["inputs"] = json!(["arm.json"]);
        std::fs::write(dir.join("gate.json"), config.to_string()).unwrap();
        let input = json!({
            "description": "the Randomise arm under a set bound, the handle-move arm leak-free",
            "seed": 1,
            "ics": 200,
            "radius": 4.0,
            "span": 1.0,
            "octaves": 4.0,
            "leak": "none",
            "randomise": { "seeds": [1, 2], "ics": 400, "fed": false },
            "expected": expected,
        });
        std::fs::write(dir.join("arm.json"), input.to_string()).unwrap();
        gate::run(&copy, "inspector-handles", &copy.join("out"))
    }

    /// A recorded bound below the arm's worst fails the gate; `bound` is the recorded value.
    fn check_fails_above(tag: &str, bound: Value) {
        let r = run_with(tag, bound, "fail");
        assert!(
            r.is_ok(),
            "the arm above its recorded bound does not fail the gate: {r:?}"
        );
    }

    #[test]
    fn randomise_arm_fails_above_recorded_bound() {
        check_fails_above("low", json!(1e-30));
    }

    negative_control!(
        randomise_arm_fails_above_recorded_bound,
        "with the bound null the arm is reported only and must not fail the gate",
        expected = "the arm above its recorded bound does not fail the gate",
        check_fails_above("null", Value::Null)
    );

    /// A recorded bound above the arm's worst passes the gate; `bound` is the recorded value.
    fn check_passes_below(tag: &str, bound: Value) {
        let r = run_with(tag, bound, "pass");
        assert!(
            r.is_ok(),
            "the arm within its recorded bound fails the gate: {r:?}"
        );
    }

    #[test]
    fn randomise_arm_passes_within_recorded_bound() {
        check_passes_below("high", json!(1.0));
    }

    negative_control!(
        randomise_arm_passes_within_recorded_bound,
        "a bound below every rounding error must fail the arm",
        expected = "the arm within its recorded bound fails the gate",
        check_passes_below("low_pass", json!(1e-30))
    );
}

/// `js_oracle_n`: the standalone Inspector page, run under Node, is an independent implementation of the shape-sphere
/// map; its point and the engine's agree on random ICs.
///
/// Criteria, before the first run: over 300 random ICs (masses on [0.4, 1.8], any gauge by a random similarity, at least
/// 60 of them clockwise), every component of the page's `n` is within 1e-12 of the engine's, the engine's `n₃` folded to
/// `|n₃|` as the page's mirror makes it (two f64 evaluations of one quantity by different routes: the page scales and
/// turns before it reads the angles, so a few ulps, and 1e-12 is far under any difference of a wrong map). The fold
/// hides the one bit on which the page and the engine differ, the hemisphere, so that bit is read apart from the page
/// (`js_oracle_n_orientation`): the engine's `n₃` has the sign of the triangle's signed area for every IC. Controls: the
/// signed point, unfolded, which a clockwise IC's `n₃` fails by `2|n₃|`, with the engine's folded points standing in for
/// the page where Node is absent; and the engine's `n₃` negated, which the orientation read fails. The comparison with
/// the page is skipped, with a message, where Node is absent.
mod js_oracle {
    use super::*;
    use engine::inspector::canonical::hopf;
    use engine::inspector::ic_edit::{PlainIc, SplitMix as Rng};
    use validation::js_oracle::{compare, orientation_agrees};

    fn states() -> Vec<PlainIc> {
        let mut rng = Rng(11);
        (0..300)
            .map(|_| {
                let mut ic = PlainIc::random(&mut rng);
                ic.rotate(rng.range(-3.0, 3.0), [0.0, 0.0]);
                ic.scale(rng.range(0.1, 10.0), [0.0, 0.0]);
                ic.boost([rng.range(-1.0, 1.0), rng.range(-1.0, 1.0)]);
                ic.translate([rng.range(-3.0, 3.0), rng.range(-3.0, 3.0)]);
                ic
            })
            .collect()
    }

    fn check_clockwise(ics: &[PlainIc]) {
        let clockwise = ics
            .iter()
            .filter(|ic| hopf(ic.m, ic.r).is_some_and(|h| h.n[2] < 0.0))
            .count();
        assert!(clockwise >= 60, "only {clockwise} clockwise ICs");
    }

    fn check_gap(gap: f64, n: usize) {
        eprintln!("js_oracle_n: largest gap {gap:e} over {n} ICs");
        assert!(
            gap <= 1e-12,
            "the page's point and the engine's disagree by {gap}"
        );
    }

    #[test]
    fn js_oracle_n() {
        let ics = states();
        check_clockwise(&ics);
        match compare(&ics, true).expect("the oracle ran") {
            None => eprintln!("js_oracle_n: skipped (no node)"),
            Some(g) => check_gap(g, ics.len()),
        }
    }

    negative_control!(
        js_oracle_n,
        "the signed point against the page's folded one: a clockwise IC's n3 differs",
        expected = "the page's point and the engine's disagree",
        {
            let ics = states();
            check_clockwise(&ics);
            let page = match validation::js_oracle::node() {
                Some(node) => validation::js_oracle::page_points(&node, &ics).unwrap(),
                None => validation::js_oracle::stand_in(&ics).unwrap(),
            };
            check_gap(
                validation::js_oracle::gap(&ics, &page, false).unwrap(),
                ics.len(),
            );
        }
    );

    fn check_orientation(ics: &[PlainIc], flip: bool) {
        let agree = orientation_agrees(ics, flip).expect("a point");
        assert!(
            agree == ics.len(),
            "the hemisphere is the triangle's orientation for only {agree} of {} ICs",
            ics.len()
        );
    }

    #[test]
    fn js_oracle_n_orientation() {
        let ics = states();
        check_clockwise(&ics);
        check_orientation(&ics, false);
    }

    negative_control!(
        js_oracle_n_orientation,
        "n3 negated: the hemisphere is the opposite of the triangle's orientation",
        expected = "the hemisphere is the triangle's orientation for only",
        check_orientation(&states(), true)
    );
}
