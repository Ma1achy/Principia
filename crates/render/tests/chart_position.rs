//! Chart position's source and result, on the CPU: the occupants' twins (`render::chart_position::field`,
//! `result_colour`) over the target's projection built natively from the one Rust source (`validation::chart_position`).
//! The device half, the occupant's own WGSL against that native build, is `chart_position_gpu`.
//!
//! **Criteria, written before the runs.**
//! - Status: on a latent chart reading `z_α` (u) and `z_q0` (v), a state whose `α` is past `ε_z·π/2` from either end and
//!   one whose `|q|` is past `q_max(1 − 2ε_q)` draw "left" at the edge of the axis they left by (`±EDGE` in the field,
//!   `±1` compacted), on the side of the clamped `z`; the states just inside draw on the chart at their own point in
//!   chart units, which compacts to `tanh(2u − 1)`; a `sim_failed`
//!   sample is undetermined (the presentation black), a `decode_failed` sample and a not-a-system pixel are blank (the
//!   canvas); the sphere target is the signed `n̂` itself, both hemispheres; the mirror-identified view is off by
//!   default and labelled in the node.
//! - Four results: on the latent momenta, left exactly where `|q| > q_max(1 − 2ε_q)` (the default `sigmoid_q`), at f64
//!   off f32's band, either side of the margin; under "No value" a left sample draws its own grey, never a chart colour.
//! - Conserved: the simplex target's point is bitwise equal at `t = 0` and at later times of a march.
//! - Frame: under the chart frame one point has one colour in any view; under the View frame the view's centre is
//!   `s = 0`, its edges `±tanh(1)`, signed by the view's orientation, and the View frame is offered only on the view's
//!   own chart.
//! - Edge clamp: over 160 seeded systems marched to `t = 8` on the latent momenta, some share left; a left axis is
//!   `±∞` in chart units and takes the edge cell of a tiling on its side; the last on-chart frame before the final
//!   exit is nearer the edge at `Δt = 0.005` than at `Δt = 0.25` (median gap in `s`, on the axis and side the next
//!   frame at that spacing left by); under "No value" it draws grey.

use render::chart_position::{
    chart_frame, chart_units, compact, decode, field, result_colour, tile, view_frame, Frame,
    Leaving, Placed, Quotient, Sample, Settings, Status, Target, Window, EDGE, LEFT_SRGB8,
    STATE_COLLISION, STATE_DECODE_FAILED, STATE_ESCAPE, STATE_SIM_FAILED, TARGET_SPHERE,
    TARGET_VIEW,
};
use render::colour::space::srgb_to_linear;
use validation::chart_position::{
    self as cp, canonical, narrow, ChartConstants, DecodeUniforms, Ic, LinkParams,
};
use validation::negative_control;

const OCCUPANT: &str = include_str!("../shaders/wgsl/frag/source/chart_position.wgsl");
const BACKGROUND: [f32; 3] = [0.01, 0.02, 0.03];
const ENDED: [f32; 3] = [0.6926, 0.2379, 0.0113];

/// What a control breaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(feature = "controls"), allow(dead_code))]
enum Fault {
    None,
    /// The sphere written on a branch: `(θ, φ)` unwrapped instead of `n̂`.
    Branch,
    /// A left state reported on the chart.
    LeftOnChart,
    /// A `decode_failed` sample projected and coloured.
    DecodeFailedProjected,
    /// A `sim_failed` sample drawn blank.
    SimFailedBlank,
    /// "Left" read from a non-finite `z`, which main's encode never gives.
    NonFiniteLeft,
    /// The mirror option with its label removed.
    Unlabelled,
    /// "No value" ignored: a left sample drawn at the clamp's colour.
    LeftAsColour,
    /// The margin of `tanh_q` and `softsign_q`, `q_max(1 − ε_q)`, in place of the default link's.
    OtherMargin,
    /// The march leaks mass.
    Leak,
    /// The View frame offered on a target other than the view's own chart.
    ViewElsewhere,
    /// The View frame taken without the view's orientation.
    Unsigned,
    /// A clamp to the wrong side.
    WrongSide,
    /// The clamped finite `z` drawn in place of the edge.
    FiniteClamp,
    /// A population with no left system.
    NoneLeft,
    /// The coarse frames as close as the fine ones.
    OneSpacing,
}

fn settings(target: u32, view: Target) -> Settings {
    Settings {
        target,
        view: view.code(),
        ..Settings::default()
    }
}

fn sample(state: u32) -> Sample {
    Sample {
        state,
        forbidden: false,
        n: [0.0, 0.0, 1.0],
    }
}

/// The source's field under `fault`.
fn field_with(fault: Fault, s: &Settings, smp: &Sample, p: &Placed) -> [f32; 4] {
    let mut smp = *smp;
    let mut p = *p;
    match fault {
        Fault::DecodeFailedProjected if smp.state == STATE_DECODE_FAILED => smp.state = 1,
        Fault::SimFailedBlank if smp.state == STATE_SIM_FAILED => smp.state = STATE_DECODE_FAILED,
        Fault::LeftOnChart => p.leaves = false,
        Fault::WrongSide => p.sides = p.sides.map(|x| -x),
        _ => {}
    }
    let mut s = *s;
    if fault == Fault::LeftAsColour {
        s.leaving = Leaving::Clamp;
    }
    let f = field(&s, &smp, &p);
    if fault == Fault::Branch && s.target == TARGET_SPHERE {
        // θ unwrapped by a turn, φ the colatitude: a chart written on a branch of the quotient.
        let [x, y, z] = smp.n;
        return [
            libm::atan2f(y, x) + core::f32::consts::TAU,
            libm::acosf(z),
            0.0,
            f[3],
        ];
    }
    f
}

/// `placed` under `fault`: the projection's left test replaced where the fault says.
fn placed_with(fault: Fault, target: Target, u: &DecodeUniforms, ic: &Ic<f32>) -> Placed {
    let mut p = cp::native(target, u, ic);
    if fault == Fault::NonFiniteLeft {
        let (_, z) = cp::clamped(ic);
        p.leaves = z.iter().any(|x| !x.is_finite());
        if !p.leaves {
            p.sides = [0.0, 0.0];
        }
    }
    p
}

/// The `k`th control's direction at the latent chart's home scale: `u ∈ [0, 1]` spans `z ∈ ±κ`, so the chart frame's
/// `tanh(2u − 1)` is SM6's `tanh(z/κ)`.
fn unit(k: usize) -> [f32; 8] {
    let mut e = [0.0; 8];
    e[k] = render::chart_position::LATENT_HOME_HALF as f32;
    e
}

/// A latent chart through the origin reading controls `a` (u) and `b` (v).
fn latent_reading(a: usize, b: usize) -> DecodeUniforms {
    cp::latent([0.0; 8], unit(a), unit(b))
}

fn eps_z() -> f64 {
    <f64 as ChartConstants>::EPS_Z
}
fn eps_q() -> f64 {
    <f64 as ChartConstants>::EPS_Q
}
fn q_max() -> f64 {
    LinkParams::<f64>::DEFAULT.q_max
}

/// A state of equal masses with `α` and the momentum `p_ρ = (q, 0.1)`.
fn state(alpha: f64, q: f64) -> Ic<f64> {
    let (a, bc) = (alpha.cos(), alpha.sin());
    canonical(
        [1.0 / 3.0; 3],
        [a, bc * 0.6, bc * 0.8],
        [q, 0.1],
        [0.05, -0.04],
    )
}

fn status(f: [f32; 4]) -> (Status, Quotient) {
    decode(f[3]).unwrap_or_else(|| panic!("the field's w {} is no status", f[3]))
}

fn sign(x: f32) -> f32 {
    if x > 0.0 {
        1.0
    } else if x < 0.0 {
        -1.0
    } else {
        0.0
    }
}

fn check_status(fault: Fault) {
    let s = settings(TARGET_VIEW, Target::Latent);
    let u = latent_reading(0, 2);
    let pi2 = core::f64::consts::FRAC_PI_2;
    let d = 2e-5;
    // α past either end of [ε_z·π/2, (1 − ε_z)·π/2], and just inside; |q| past q_max(1 − 2ε_q) on either side.
    let alpha_low = 0.25 * eps_z() * pi2;
    let alpha_high = pi2 - alpha_low;
    let alpha_in = 4.0 * eps_z() * pi2;
    let q_out = (1.0 - 2.0 * eps_q() + d) * q_max();
    let q_in = (1.0 - 2.0 * eps_q() - d) * q_max();
    let cases: [(&str, f64, f64, Option<usize>); 6] = [
        ("α below its margin", alpha_low, 0.1, Some(0)),
        ("α above its margin", alpha_high, 0.1, Some(0)),
        ("α just inside", alpha_in, 0.1, None),
        ("q past its margin", 0.6, q_out, Some(1)),
        ("−q past its margin", 0.6, -q_out, Some(1)),
        ("q just inside", 0.6, q_in, None),
    ];
    let mut alpha_sides = Vec::new();
    for (name, alpha, q, left_by) in cases {
        let ic = narrow(&state(alpha, q));
        let p = placed_with(fault, Target::Latent, &u, &ic);
        let f = field_with(fault, &s, &sample(1), &p);
        let (st, quotient) = status(f);
        assert_eq!(
            quotient,
            Quotient::Plane,
            "{name}: the latent chart's quotient"
        );
        match left_by {
            Some(k) => {
                assert_eq!(
                    st,
                    Status::Left,
                    "{name}: a left state is not drawn as left"
                );
                let (bits, z) = cp::clamped(&ic);
                let control = if k == 0 { 0 } else { 2 };
                assert!(
                    bits & (1 << control) != 0,
                    "{name}: control {control} is not clamped"
                );
                assert_eq!(
                    f[k],
                    sign(z[control]) * EDGE,
                    "{name}: the edge drawn is not the side of the clamped z ({})",
                    z[control]
                );
                assert_eq!(
                    compact(f, k, false, &s.window),
                    sign(z[control]),
                    "{name}: the left axis does not compact to the edge ±1"
                );
                if k == 0 {
                    alpha_sides.push(f[0]);
                }
            }
            None => {
                assert_eq!(
                    st,
                    Status::On,
                    "{name}: an on-chart state is not drawn on the chart"
                );
                for (k, uk) in p.point.into_iter().enumerate() {
                    assert_eq!(f[k], uk, "{name}: the on-chart point is not in chart units");
                    assert_eq!(
                        compact(f, k, false, &s.window),
                        chart_frame(uk, false),
                        "{name}: the on-chart point does not compact to the chart's own coordinate"
                    );
                }
                assert_eq!(
                    chart_units(&p),
                    p.point,
                    "{name}: chart units of an on-chart point"
                );
            }
        }
    }
    // cos 2α = n₁: the two ends of α are the two sides.
    assert_eq!(alpha_sides.len(), 2, "both α ends left");
    assert!(
        alpha_sides[0] == -alpha_sides[1] && alpha_sides[0] != 0.0,
        "the two ends of α left by the same side: {alpha_sides:?}"
    );

    // The failed and the unplaced samples.
    let on = cp::native(Target::Latent, &u, &narrow(&state(0.6, 0.1)));
    let failed = field_with(fault, &s, &sample(STATE_SIM_FAILED), &on);
    assert_eq!(
        status(failed).0,
        Status::Undetermined,
        "a sim_failed sample is not undetermined"
    );
    let black = result_colour(failed, BACKGROUND, ENDED).expect("a colour");
    let invalid =
        render::present::PRESENT_INVALID_SRGB8.map(|v| srgb_to_linear(f32::from(v) / 255.0));
    assert_eq!(
        black, invalid,
        "an undetermined sample is not the presentation black"
    );
    let undecoded = field_with(fault, &s, &sample(STATE_DECODE_FAILED), &on);
    assert_eq!(
        result_colour(undecoded, BACKGROUND, ENDED),
        Some(BACKGROUND),
        "a decode_failed sample is projected and coloured"
    );
    let forbidden = Sample {
        forbidden: true,
        ..sample(1)
    };
    assert_eq!(
        result_colour(field_with(fault, &s, &forbidden, &on), BACKGROUND, ENDED),
        Some(BACKGROUND),
        "a not-a-system pixel is coloured"
    );

    // The sphere: the signed n̂ over the whole sphere, both hemispheres, point for point.
    let sphere = settings(TARGET_SPHERE, Target::Latent);
    for i in 0..24 {
        for j in 0..12 {
            let th = (i as f32 + 0.5) * core::f32::consts::TAU / 24.0;
            let ph = (j as f32 + 0.5) * core::f32::consts::PI / 12.0;
            let n = [
                libm::sinf(ph) * libm::cosf(th),
                libm::sinf(ph) * libm::sinf(th),
                libm::cosf(ph),
            ];
            let smp = Sample { n, ..sample(1) };
            let f = field_with(fault, &sphere, &smp, &on);
            assert_eq!(
                status(f),
                (Status::On, Quotient::Sphere),
                "the sphere's status"
            );
            assert_eq!(
                [f[0], f[1], f[2]],
                n,
                "the sphere target is not the signed n̂ at θ {th}, φ {ph}"
            );
        }
    }

    // The mirror-identified view: declared, optional, off by default, labelled.
    let text = if fault == Fault::Unlabelled {
        OCCUPANT.replace(" \"Mirror images\"", "")
    } else {
        OCCUPANT.to_owned()
    };
    assert!(
        !Settings::default().mirror,
        "the mirror-identified view is on by default"
    );
    assert!(
        text.contains("// @uniform mirror: u32 = 0 [0, 1]"),
        "the mirror option is not declared off by default"
    );
    assert!(
        text.contains(
            "// @control mirror choice(\"Off\", \"Mirror-identified\") \"Mirror images\""
        ),
        "the mirror-identified view is not labelled in the node"
    );
    let lower = Sample {
        n: [0.6, 0.0, -0.8],
        ..sample(1)
    };
    let folded = Settings {
        mirror: true,
        ..sphere
    };
    let f = field(&folded, &lower, &on);
    assert_eq!(
        [f[0], f[1], f[2]],
        [0.6, 0.0, 0.8],
        "the mirror-identified view does not fold n₃"
    );
}

#[test]
fn chart_position_status() {
    check_status(Fault::None);
}

#[cfg_attr(not(feature = "controls"), allow(dead_code))]
/// Runs `check` under each fault, and panics with `expected` only if every one of them fails it.
fn every_fault_fails(expected: &str, faults: &[Fault], check: fn(Fault)) {
    for &fault in faults {
        let failed = std::panic::catch_unwind(|| check(fault)).is_err();
        assert!(failed, "the control {fault:?} passed the check");
    }
    panic!("{expected}");
}

negative_control!(
    chart_position_status,
    "a branch, a left state on the chart, a projected decode_failed, a blank sim_failed, a left read from a \
     non-finite z and an unlabelled mirror option must each fail",
    expected = "every status control failed",
    every_fault_fails(
        "every status control failed",
        &[
            Fault::Branch,
            Fault::LeftOnChart,
            Fault::DecodeFailedProjected,
            Fault::SimFailedBlank,
            Fault::NonFiniteLeft,
            Fault::Unlabelled,
        ],
        check_status,
    )
);

fn check_four_results(fault: Fault) {
    let u = latent_reading(2, 3);
    let margin = if fault == Fault::OtherMargin {
        q_max() * (1.0 - eps_q())
    } else {
        q_max() * (1.0 - 2.0 * eps_q())
    };
    let s = Settings {
        leaving: Leaving::None,
        ..settings(TARGET_VIEW, Target::Latent)
    };
    let grey = LEFT_SRGB8.map(|v| srgb_to_linear(f32::from(v) / 255.0));
    let mut counted = [0u32; 2];
    // Either side of the default link's margin at 10⁻⁷ to 10⁻⁵ of q_max, and between the two links' margins.
    let mut qs = Vec::new();
    for d in [1e-7, 1e-6, 1e-5] {
        for side in [-1.0, 1.0] {
            qs.push((1.0 - 2.0 * eps_q() + side * d) * q_max());
        }
    }
    qs.push((1.0 - 1.5 * eps_q()) * q_max());
    for q in qs.iter().flat_map(|&q| [q, -q]) {
        let ic = state(0.6, q);
        let p64 = cp::native64(Target::Latent, &u, &ic);
        let left = q.abs() > margin;
        assert_eq!(
            p64.leaves,
            left,
            "|q| = {} against the margin {margin}: left is {}",
            q.abs(),
            p64.leaves
        );
        counted[usize::from(left)] += 1;
        let p = cp::placed(Target::Latent, &u, &p64);
        let f = field_with(fault, &s, &sample(1), &p);
        let colour = result_colour(f, BACKGROUND, ENDED).expect("a colour");
        if left {
            assert_eq!(
                status(f).0,
                Status::LeftNone,
                "a left sample under No value is not left"
            );
            assert_eq!(
                colour, grey,
                "a left sample under No value draws a colour, not its grey"
            );
        } else {
            assert_eq!(
                status(f).0,
                Status::On,
                "|q| = {} is not on the chart",
                q.abs()
            );
        }
    }
    assert!(
        counted[0] > 0 && counted[1] > 0,
        "the states do not straddle the margin: {counted:?}"
    );
}

#[test]
fn chart_position_four_results() {
    check_four_results(Fault::None);
}

negative_control!(
    chart_position_four_results,
    "a left sample drawn as a clamped colour and a margin taken from another link must each fail",
    expected = "every four-results control failed",
    every_fault_fails(
        "every four-results control failed",
        &[Fault::LeftAsColour, Fault::OtherMargin],
        check_four_results,
    )
);

/// The bodies' accelerations under Newton's law, `G = 1`.
fn accelerations(m: [f64; 3], r: [[f64; 2]; 3]) -> [[f64; 2]; 3] {
    let mut a = [[0.0; 2]; 3];
    for (i, ai) in a.iter_mut().enumerate() {
        for (j, (mj, rj)) in m.iter().zip(r).enumerate() {
            if i != j {
                let d = [rj[0] - r[i][0], rj[1] - r[i][1]];
                let r3 = (d[0] * d[0] + d[1] * d[1]).sqrt().powi(3);
                ai[0] += mj * d[0] / r3;
                ai[1] += mj * d[1] / r3;
            }
        }
    }
    a
}

/// One kick-drift-kick step of `dt` (the test's own march), leaking `leak` of `m₀` into `m₁` per step under the control.
fn step(ic: &mut Ic<f64>, dt: f64, leak: f64) {
    let a = accelerations(ic.m, ic.r);
    for (((p, r), m), a) in ic.p.iter_mut().zip(ic.r.iter_mut()).zip(ic.m).zip(a) {
        for ((pk, rk), ak) in p.iter_mut().zip(r.iter_mut()).zip(a) {
            *pk += 0.5 * dt * m * ak;
            *rk += dt * *pk / m;
        }
    }
    let a = accelerations(ic.m, ic.r);
    for ((p, m), a) in ic.p.iter_mut().zip(ic.m).zip(a) {
        for (pk, ak) in p.iter_mut().zip(a) {
            *pk += 0.5 * dt * m * ak;
        }
    }
    ic.m[0] -= leak;
    ic.m[1] += leak;
}

fn check_conserved(fault: Fault) {
    let u = cp::uniforms(Target::MassSimplex);
    let leak = if fault == Fault::Leak { 1e-4 } else { 0.0 };
    for (i, m) in [
        [0.2, 0.3, 0.5],
        [1.0 / 3.0; 3],
        [0.5, 0.25, 0.25],
        [0.15, 0.6, 0.25],
    ]
    .into_iter()
    .enumerate()
    {
        let mut ic = canonical(m, [0.8, 0.36, 0.48], [0.1, 0.05], [-0.05, 0.08]);
        let at0 = cp::native(Target::MassSimplex, &u, &narrow(&ic));
        for t in 1..=4 {
            for _ in 0..50 {
                step(&mut ic, 0.01, leak);
            }
            let later = cp::native(Target::MassSimplex, &u, &narrow(&ic));
            assert_eq!(
                later.point.map(f32::to_bits),
                at0.point.map(f32::to_bits),
                "system {i}: the simplex point moved by t = {}",
                f64::from(t) * 0.5
            );
        }
    }
}

#[test]
fn chart_position_conserved() {
    check_conserved(Fault::None);
}

negative_control!(
    chart_position_conserved,
    "a mass leaking into the march must fail",
    expected = "the simplex point moved",
    check_conserved(Fault::Leak)
);

fn check_frame(fault: Fault) {
    let p = Placed {
        point: [0.37, 0.81],
        leaves: false,
        sides: [0.0; 2],
    };
    let colour = |s: &Settings| {
        result_colour(field(s, &sample(1), &p), BACKGROUND, ENDED).map(|c| c.map(f32::to_bits))
    };
    // Chart frame: two views of one point.
    let a = Settings {
        window: Window {
            centre: [0.5, 0.5],
            half: [0.5, 0.5],
        },
        ..settings(TARGET_VIEW, Target::Latent)
    };
    let b = Settings {
        window: Window {
            centre: [0.3, 0.9],
            half: [0.01, -0.02],
        },
        ..a
    };
    assert_eq!(
        colour(&a),
        colour(&b),
        "under the chart frame one point has two colours"
    );
    // View frame: the centre is 0, the edges ±tanh(1), signed by orientation.
    let unsigned = |h: f32| if fault == Fault::Unsigned { h.abs() } else { h };
    // Dyadic centres and half-widths, so `c ± h` is exact in f32 and the edge is the map's, not a rounding's.
    for (c, h) in [(0.3125f32, 0.0078125f32), (0.75, -0.015625), (0.5, 0.5)] {
        let v = |u: f32| view_frame(u, c, unsigned(h));
        assert_eq!(v(c), 0.0, "the view's centre is not s = 0");
        // The view's right edge u = c + |h| is +tanh(1) in a view the right way round and −tanh(1) in a flipped one.
        let t1 = libm::tanhf(1.0);
        let sg = sign(h);
        let (right, left) = (v(c + h.abs()), v(c - h.abs()));
        assert!(
            (right - sg * t1).abs() <= f32::EPSILON && (left + sg * t1).abs() <= f32::EPSILON,
            "the view's edges are not ±tanh(1) signed by its orientation {sg}: {left}, {right}"
        );
    }
    // The View frame on the view's own chart only.
    let view = Settings {
        frame: Frame::View,
        window: Window {
            centre: [0.37, 0.81],
            half: [0.1, 0.1],
        },
        ..settings(TARGET_VIEW, Target::Latent)
    };
    let fv = field(&view, &sample(1), &p);
    assert_eq!(fv[2], 1.0, "the View frame is not flagged in the field");
    assert_eq!(
        [0, 1].map(|k| compact(fv, k, false, &view.window)),
        [0.0, 0.0],
        "the View frame's centre on the view's chart"
    );
    let sphere = Settings {
        target: TARGET_SPHERE,
        ..view
    };
    let effective = |s: &Settings| {
        if fault == Fault::ViewElsewhere {
            s.frame
        } else {
            render::chart_position::effective(s.frame, s.target)
        }
    };
    assert_eq!(
        effective(&view),
        Frame::View,
        "the View frame is not offered on the view's own chart"
    );
    assert_eq!(
        effective(&sphere),
        Frame::Chart,
        "the View frame is offered on another target"
    );
}

#[test]
fn chart_position_frame() {
    check_frame(Fault::None);
}

negative_control!(
    chart_position_frame,
    "a View frame offered on another target and one not signed by orientation must each fail",
    expected = "every frame control failed",
    every_fault_fails(
        "every frame control failed",
        &[Fault::ViewElsewhere, Fault::Unsigned],
        check_frame
    )
);

/// The edge clamp's march: `n` seeded systems marched to `t = 8` at `Δt = 0.005`, each frame's placement on the latent
/// momenta, the frames kept every `stride` steps.
struct Gaps {
    left: usize,
    systems: usize,
    fine: Vec<f64>,
    coarse: Vec<f64>,
    /// The closest pair's separation at the first left frame after the last on-chart one, and over every frame.
    exit_separation: Vec<f64>,
    separation: Vec<f64>,
}

fn closest(ic: &Ic<f64>) -> f64 {
    let d = |i: usize, j: usize| (ic.r[i][0] - ic.r[j][0]).hypot(ic.r[i][1] - ic.r[j][1]);
    d(0, 1).min(d(0, 2)).min(d(1, 2))
}

fn edge_march(fault: Fault) -> Gaps {
    let u = latent_reading(2, 4);
    let s = settings(TARGET_VIEW, Target::Latent);
    let (dt, steps) = (0.005, 1600usize);
    let coarse = if fault == Fault::OneSpacing {
        1
    } else {
        50usize
    };
    let mut seed = 0x5eed_0047_c1a3_0001u64;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    let systems = 160;
    let mut gaps = Gaps {
        left: 0,
        systems,
        fine: Vec::new(),
        coarse: Vec::new(),
        exit_separation: Vec::new(),
        separation: Vec::new(),
    };
    for _ in 0..systems {
        let w = [0.2 + next(), 0.2 + next(), 0.2 + next()];
        let t: f64 = w.iter().sum();
        let m = w.map(|x| x / t);
        let (a, b, c) = (0.2 + next(), next() * 2.0 - 1.0, next() * 2.0 - 1.0);
        let n = (a * a + b * b + c * c).sqrt();
        let pr = [(next() - 0.5) * 0.6, (next() - 0.5) * 0.6];
        let pl = [(next() - 0.5) * 0.6, (next() - 0.5) * 0.6];
        let mut ic = canonical(m, [a / n, b / n, c / n], pr, pl);
        let mut frames = Vec::with_capacity(steps + 1);
        let mut separations = vec![closest(&ic)];
        let place =
            |ic: &Ic<f64>| cp::placed(Target::Latent, &u, &cp::native64(Target::Latent, &u, ic));
        frames.push(place(&ic));
        for _ in 0..steps {
            step(&mut ic, dt, 0.0);
            if ic
                .r
                .iter()
                .flatten()
                .chain(ic.p.iter().flatten())
                .any(|x| !x.is_finite())
            {
                break;
            }
            frames.push(place(&ic));
            separations.push(closest(&ic));
        }
        let Some(&end) = frames.last() else { continue };
        let end = if fault == Fault::NoneLeft {
            Placed {
                leaves: false,
                ..end
            }
        } else {
            end
        };
        if !end.leaves || frames.len() < steps + 1 {
            continue;
        }
        let Some(k) = (0..2).find(|&k| end.sides[k] != 0.0) else {
            continue;
        };
        gaps.left += 1;
        let f = field_with(fault, &s, &sample(1), &end);
        // The edge on the projection's own output: ±1 compacted, ±∞ in chart units, the tiling's edge cell.
        let edge = if fault == Fault::FiniteClamp {
            chart_frame(end.point[k], false)
        } else {
            compact(f, k, false, &s.window)
        };
        assert_eq!(
            edge, end.sides[k],
            "the left axis is not drawn at the edge it left by"
        );
        let units = if fault == Fault::FiniteClamp {
            end.point
        } else {
            chart_units(&end)
        };
        let cell = tile(units, [0.0, 0.0], [1.0, 1.0], [16, 16]);
        let want = if end.sides[k] > 0.0 { 15 } else { 0 };
        assert_eq!(
            cell[k], want,
            "the left axis does not take the tiling's edge cell on its side (units {units:?})"
        );
        let (bits, z) = (
            cp::native64(Target::Latent, &u, &ic).clamped,
            cp::native64(Target::Latent, &u, &ic).z,
        );
        let control = if k == 0 { 2 } else { 4 };
        if bits & (1 << control) != 0 {
            assert_eq!(
                f[k],
                sign(z[control] as f32) * EDGE,
                "the clamp drew the wrong side"
            );
        }
        // The last on-chart frame before the final exit, at each frame spacing, against the edge the next frame at that
        // spacing left by. Don't take the axis and side from the run's end: a system off the chart can leave by the
        // other axis, or cross back over its first, and the gap is then a mid-chart value.
        let gap = |stride: usize| {
            let last = (0..frames.len())
                .rev()
                .step_by(stride)
                .find(|&i| !frames[i].leaves)?;
            let exit = frames.get(last + stride)?;
            let k = (0..2).find(|&k| exit.sides[k] != 0.0)?;
            Some(f64::from(
                (chart_frame(frames[last].point[k], false) - exit.sides[k]).abs(),
            ))
        };
        if let Some(last) = (0..frames.len()).rev().find(|&i| !frames[i].leaves) {
            gaps.exit_separation.push(separations[last + 1]);
            gaps.separation.extend(&separations);
        }
        if let (Some(a), Some(b)) = (gap(1), gap(coarse)) {
            gaps.fine.push(a);
            gaps.coarse.push(b);
        }
        // Under "No value" a left pixel draws its own grey.
        let none = Settings {
            leaving: Leaving::None,
            ..s
        };
        let grey = LEFT_SRGB8.map(|v| srgb_to_linear(f32::from(v) / 255.0));
        assert_eq!(
            result_colour(field(&none, &sample(1), &end), BACKGROUND, ENDED),
            Some(grey),
            "a left pixel under No value is not its grey"
        );
    }
    gaps
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

fn check_edge_clamp(fault: Fault) {
    let g = edge_march(fault);
    assert!(g.left > 0, "no system left the chart: the test cannot fire");
    assert!(
        !g.fine.is_empty(),
        "no left system was on the chart before it left"
    );
    let (fine, coarse) = (median(g.fine.clone()), median(g.coarse.clone()));
    eprintln!(
        "chart_position_edge_clamp: {} of {} systems left by t = 8; {} with an exit; median gap in s {fine:.4} at Δt = \
         0.005, {coarse:.4} at Δt = 0.25; closest pair at the exit step, median {:.4}, against {:.4} over every \
         frame (reported)",
        g.left,
        g.systems,
        g.fine.len(),
        median(g.exit_separation.clone()),
        median(g.separation.clone())
    );
    assert!(
        fine < coarse,
        "the median gap at Δt = 0.005 ({fine}) is not below that at Δt = 0.25 ({coarse})"
    );
}

#[test]
fn chart_position_edge_clamp() {
    check_edge_clamp(Fault::None);
}

negative_control!(
    chart_position_edge_clamp,
    "a clamp to the wrong side, the clamped finite z drawn in place of the edge, a population with no left system and \
     coarse frames as close as the fine ones must each fail",
    expected = "every edge-clamp control failed",
    every_fault_fails(
        "every edge-clamp control failed",
        &[
            Fault::WrongSide,
            Fault::FiniteClamp,
            Fault::NoneLeft,
            Fault::OneSpacing,
        ],
        check_edge_clamp,
    )
);

#[test]
fn chart_position_ended() {
    // After its end: an escaped or collided run takes the node's colour under "Outcome colour", holds under "Hold".
    let p = Placed {
        point: [0.4, 0.6],
        leaves: false,
        sides: [0.0; 2],
    };
    let hold = settings(TARGET_VIEW, Target::Latent);
    let paint = Settings {
        after_end: true,
        ..hold
    };
    for state in [STATE_ESCAPE, STATE_COLLISION] {
        assert_eq!(
            status(field(&hold, &sample(state), &p)).0,
            Status::On,
            "a held end is not on the chart"
        );
        assert_eq!(
            result_colour(field(&paint, &sample(state), &p), BACKGROUND, ENDED),
            Some(ENDED),
            "an ended run does not take the after-its-end colour"
        );
    }
    assert_eq!(
        status(field(&paint, &sample(1), &p)).0,
        Status::On,
        "a running system is painted as ended"
    );
}

negative_control!(
    chart_position_ended,
    "a held end painted must fail",
    expected = "a held end is not on the chart",
    {
        let p = Placed {
            point: [0.4, 0.6],
            leaves: false,
            sides: [0.0; 2],
        };
        let paint = Settings {
            after_end: true,
            ..settings(TARGET_VIEW, Target::Latent)
        };
        assert_eq!(
            status(field(&paint, &sample(STATE_ESCAPE), &p)).0,
            Status::On,
            "a held end is not on the chart"
        );
    }
);
