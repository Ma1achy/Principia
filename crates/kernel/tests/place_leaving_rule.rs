//! The leaving rule (`kernel::encode::place`; design `principia_state_map.md` SM5): on the encode route `place`'s status
//! is `Left` exactly where a latent control a shown axis reads with non-zero weight is clamped, each link by its own
//! margin; and a later state, signed, places continuously through a syzygy.
//!
//! **Criteria, written before the first run.**
//!
//! `place_leaving_rule`. For each link the register has a margin for, on the latent chart showing that control and
//! another: a state built at `reach − δ` is `Placed`, one at `reach + δ` is `Left`, `δ = 2·10⁻⁷` of the control's
//! range, with `reach` the margin SM5 gives:
//!
//! | link | control | clamped where |
//! |---|---|---|
//! | `sigmoid_q` | `q` | `|q| > q_max(1 − 2ε_q)` |
//! | `tanh_q`, `softsign_q` | `q` | `|q| > q_max(1 − ε_q)` |
//! | `softmax_tanh` | `μ` | `|μ| > μ_max(1 − ε_μ)` |
//! | `sigmoid_alpha` | `α` | `α < ε_z·π/2` |
//!
//! `δ` is below the gap between two links' margins (`ε_q = 10⁻⁶` apart), so a margin taken from another link
//! misclassifies one of the two states. A clamped control the chart's axes do not read (zero weight) leaves the
//! state `Placed`. Controls: the sigmoid link judged by the `tanh_q` margin fails; the clamp read on a control the
//! axes do not show fails.
//!
//! `signed_later_states`. On the latent chart showing the two momentum `y` controls (`z_q1`, `z_q3`), a free flight of
//! three bodies through a syzygy (the line `n_w = 0`), 400 samples: at least one sign change of `n_w` and 100
//! samples (so the test cannot pass without a syzygy), and every consecutive pair's place step at most 1 times the
//! state's own step in the block metric (the place moves within the step's motion). A state moves fastest at the close
//! passage, so a bound on the place step alone would call that motion a jump. Control: the mirror-identified reading
//! fails the same check.

use kernel::chart::Latent;
use kernel::decode::Ic;
use kernel::encode::place::{blocks, place, Reading, Settings, Status};
use kernel::generated::constants::ChartConstants;
use kernel::generated::links::{
    Defaults, LinkParams, PeriodicBeta, Select, SigmoidAlpha, SigmoidQ, SoftmaxTanh, SoftsignQ,
    TanhQ,
};
use validation::negative_control;

use kernel::chart::lock_solve::{Damping, Spec};

fn settings(reading: Reading) -> Settings {
    Settings {
        solve: Spec::new(
            200,
            32.0 * f64::EPSILON,
            1e-10,
            1e-12,
            Damping {
                initial: 1e-3,
                increase: 10.0,
                decrease: 0.1,
                ceiling: 1e12,
            },
        ),
        tolerance: 128.0 * f64::EPSILON,
        distinct: 1e-6,
        reading,
        params: LinkParams::DEFAULT,
        curve_tolerance: 0.0,
    }
}

/// A canonical state from its masses and Jacobi data: `ρ̃ = (a, 0)`, `λ̃ = (b, c)` with `a² + b² + c² = 1`, the Jacobi
/// momenta `p_ρ`, `p_λ`.
fn canonical(m: [f64; 3], [a, b, c]: [f64; 3], p_rho: [f64; 2], p_lambda: [f64; 2]) -> Ic<f64> {
    let m01 = m[0] + m[1];
    let mu_rho = m[0] * m[1] / m01;
    let mu_lambda = m[2] * m01;
    let rho = [a / mu_rho.sqrt(), 0.0];
    let lambda = [b / mu_lambda.sqrt(), c / mu_lambda.sqrt()];
    let w1 = m[1] / m01;
    let r0 = [
        -w1 * rho[0] - m[2] * lambda[0],
        -w1 * rho[1] - m[2] * lambda[1],
    ];
    let r1 = [r0[0] + rho[0], r0[1] + rho[1]];
    let r2 = [m01 * lambda[0], m01 * lambda[1]];
    let p2 = p_lambda;
    let p1 = [p_rho[0] - w1 * p2[0], p_rho[1] - w1 * p2[1]];
    let p0 = [-p1[0] - p2[0], -p1[1] - p2[1]];
    Ic {
        m,
        r: [r0, r1, r2],
        p: [p0, p1, p2],
    }
}

fn unit(e: usize) -> [f64; 8] {
    let mut q = [0.0; 8];
    q[e] = 1.0;
    q
}

/// The chart showing controls `h` and `v`.
fn showing(h: usize, v: usize) -> Latent<f64> {
    Latent {
        z0: [0.0; 8],
        q1: unit(h),
        q2: unit(v),
    }
}

/// The status of `ic` on the chart `chart` under the selection `S`.
fn status<S>(chart: &Latent<f64>, ic: &Ic<f64>) -> Status
where
    S: kernel::generated::links::Selection,
    S::MassLink: kernel::encode::SimplexClamp,
{
    place::<S, _, 1>(chart, ic, &[[0.5, 0.5]], &settings(Reading::Signed)).status
}

/// How the margins are broken, for the controls.
#[derive(Clone, Copy, PartialEq)]
enum Fault {
    None,
    /// The sigmoid link read with `tanh_q`'s margin.
    OtherLinksMargin,
    /// The clamped control is not one the axes show.
    UnshownControl,
}

const DELTA: f64 = 2e-7;

/// A momentum control `q0` at `reach·q_max ± δ`, on a chart showing it (and `q2`), for link `S` with `margin`.
fn momentum_link<S>(name: &str, margin: f64, fault: Fault)
where
    S: kernel::generated::links::Selection,
    S::MassLink: kernel::encode::SimplexClamp,
{
    let q_max = LinkParams::<f64>::DEFAULT.q_max;
    let shown = if fault == Fault::UnshownControl {
        showing(4, 5)
    } else {
        showing(2, 4)
    };
    let m = [1.0 / 3.0; 3];
    for (offset, left) in [(-DELTA, false), (DELTA, true)] {
        let q = (margin + offset) * q_max;
        let ic = canonical(m, [0.8, 0.36, 0.48], [q, 0.1], [0.05, -0.04]);
        let got = status::<S>(&shown, &ic);
        let expected = if left { Status::Left } else { Status::Placed };
        assert_eq!(
            got, expected,
            "{name}: |q| = {} of q_max against the margin {margin}: the margin is not the link's own",
            q / q_max
        );
    }
}

fn leaving(fault: Fault) {
    let eps_q = <f64 as ChartConstants>::EPS_Q;
    let eps_mu = <f64 as ChartConstants>::EPS_MU;
    let eps_z = <f64 as ChartConstants>::EPS_Z;
    type Sig =
        Select<SoftmaxTanh, SigmoidAlpha, PeriodicBeta, SigmoidQ, SigmoidQ, SigmoidQ, SigmoidQ>;
    type Tanh = Select<SoftmaxTanh, SigmoidAlpha, PeriodicBeta, TanhQ, TanhQ, TanhQ, TanhQ>;
    type Soft =
        Select<SoftmaxTanh, SigmoidAlpha, PeriodicBeta, SoftsignQ, SoftsignQ, SoftsignQ, SoftsignQ>;
    let sigmoid_margin = if fault == Fault::OtherLinksMargin {
        1.0 - eps_q
    } else {
        1.0 - 2.0 * eps_q
    };
    momentum_link::<Sig>("sigmoid_q", sigmoid_margin, fault);
    momentum_link::<Tanh>("tanh_q", 1.0 - eps_q, fault);
    momentum_link::<Soft>("softsign_q", 1.0 - eps_q, fault);

    // The mass link: μ₁ at ±μ_max(1 − ε_μ), μ₂ = 0.1.
    let mu_max = LinkParams::<f64>::DEFAULT.mu_max;
    let shown = if fault == Fault::UnshownControl {
        showing(2, 4)
    } else {
        showing(6, 2)
    };
    for (offset, left) in [(-DELTA, false), (DELTA, true)] {
        let mu1 = (1.0 - eps_mu + offset) * mu_max;
        let w = [1.0, mu1.exp(), 0.1f64.exp()];
        let total: f64 = w.iter().sum();
        let m = w.map(|x| x / total);
        let ic = canonical(m, [0.8, 0.36, 0.48], [0.05, 0.1], [0.05, -0.04]);
        let expected = if left { Status::Left } else { Status::Placed };
        assert_eq!(
            status::<Defaults>(&shown, &ic),
            expected,
            "softmax_tanh: μ₁ = {} of μ_max against the margin: the margin is not the link's own",
            mu1 / mu_max
        );
    }

    // The α link: sin α = ‖λ̃‖ at ε_z·π/2.
    let shown = if fault == Fault::UnshownControl {
        showing(2, 4)
    } else {
        showing(0, 2)
    };
    let edge = eps_z * core::f64::consts::FRAC_PI_2;
    for (offset, left) in [(DELTA, false), (-DELTA, true)] {
        let alpha = edge * (1.0 + offset / eps_z);
        let (a, bc) = (alpha.cos(), alpha.sin());
        let ic = canonical(
            [1.0 / 3.0; 3],
            [a, bc * 0.6, bc * 0.8],
            [0.05, 0.1],
            [0.05, -0.04],
        );
        let expected = if left { Status::Left } else { Status::Placed };
        assert_eq!(
            status::<Defaults>(&shown, &ic),
            expected,
            "sigmoid_alpha: α = {alpha:e} against the margin {edge:e}: the margin is not the link's own"
        );
    }
}

#[test]
fn place_leaving_rule() {
    leaving(Fault::None);
}

negative_control!(
    place_leaving_rule,
    "a margin taken from another link must misclassify a state",
    expected = "the margin is not the link's own",
    leaving(Fault::OtherLinksMargin)
);

#[test]
fn place_leaving_rule_shown_axes() {
    leaving(Fault::None);
}

negative_control!(
    place_leaving_rule_shown_axes,
    "a clamped control the axes do not show must not leave the chart: read as left it fails",
    expected = "the margin is not the link's own",
    leaving(Fault::UnshownControl)
);

// ── Later states ───────────────────────────────────────────────────────────────────────────────────────────────────

/// A free flight through a syzygy, `samples` states: positions `r(t) = r₀ + p t/m`, momenta constant.
fn flight(samples: usize) -> Vec<Ic<f64>> {
    let m = [0.5, 0.3, 0.2];
    let r0 = [[-1.0, 0.0], [1.0, 0.4], [0.1, 1.0]];
    let p = [[0.12, 0.05], [-0.1, 0.02], [-0.02, -0.07]];
    (0..samples)
        .map(|k| {
            let t = 14.0 * k as f64 / (samples - 1) as f64;
            let r = std::array::from_fn(|i| {
                [r0[i][0] + p[i][0] / m[i] * t, r0[i][1] + p[i][1] / m[i] * t]
            });
            Ic { m, r, p }
        })
        .collect()
}

fn later(reading: Reading) {
    let samples = 400;
    let states = flight(samples);
    let canonical_blocks = |ic: &Ic<f64>| blocks(&kernel::canon::canonicalise(ic).ic);
    let crossings = states
        .windows(2)
        .filter(|s| canonical_blocks(&s[0])[4] * canonical_blocks(&s[1])[4] < 0.0)
        .count();
    assert!(
        crossings >= 1 && samples >= 100,
        "the flight does not pass a syzygy: no sign change of n_w"
    );
    let chart = showing(3, 5);
    let set = settings(reading);
    let mut worst: f64 = 0.0;
    let mut previous = None;
    for ic in &states {
        let point = place::<Defaults, _, 1>(&chart, ic, &[[0.5, 0.5]], &set).point;
        let b = canonical_blocks(ic);
        if let Some((before, before_blocks)) = previous {
            let before: [f64; 2] = before;
            let before_blocks: [f64; 9] = before_blocks;
            let step = ((point[0] - before[0]).powi(2) + (point[1] - before[1]).powi(2)).sqrt();
            let motion = (0..9)
                .map(|k| (b[k] - before_blocks[k]).powi(2))
                .sum::<f64>()
                .sqrt();
            worst = worst.max(step / motion);
        }
        previous = Some((point, b));
    }
    println!("signed_later_states [{reading:?}]: {crossings} syzygies, worst place step over state step {worst:.3}");
    assert!(
        worst <= 1.0,
        "the place jumps: a step of {worst:.3} of the state's own motion"
    );
}

#[test]
fn signed_later_states() {
    later(Reading::Signed);
}

negative_control!(
    signed_later_states,
    "the canonical mirror applied to a later state makes the place jump",
    expected = "the place jumps",
    later(Reading::MirrorIdentified)
);
