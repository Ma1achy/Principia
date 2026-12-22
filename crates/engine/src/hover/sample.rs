//! The Trajectory panel's sample of a hover trace: the contract's [`Sample`] (`contract::sample`) read off the f64 march
//! the line is drawn from. The shape-sphere path, the bodies' paths in the centre-of-mass frame and the energy drift are
//! of the march's sync boundaries, equal steps of time; the minimum separation is of every step.
//!
//! What the hover does not compute is not invented: the FTLE is a stain quantity of a shadow march the hover does not
//! make, and reads as none; the panel shows a dash. The F₂ word is the field's own, decoded from the word the trace
//! carries; a trace cut short has none, an empty string.

use kernel::decode::Ic;
use kernel::encode::encode;
use kernel::generated::links::Defaults;

use super::Trace;
use crate::contract::display;
use crate::contract::sample::{Sample, Start};
use crate::precision::rk45;

/// The shape sphere's `(θ, φ)` of the configuration `(m, r)`, `n = (sin φ cos θ, sin φ sin θ, cos φ)`, `θ` in `[0, 2π)`
/// (chart_reference §3.1: the Jacobi coordinates before any canonicalisation).
pub fn shape_of(ic: &Ic<f64>) -> [f64; 2] {
    let [m0, m1, m2] = ic.m;
    let m01 = m0 + m1;
    let (mur, mul) = (m0 * m1 / m01, m2 * m01);
    let r = &ic.r;
    let rho = [r[1][0] - r[0][0], r[1][1] - r[0][1]];
    let c01 = [
        (m0 * r[0][0] + m1 * r[1][0]) / m01,
        (m0 * r[0][1] + m1 * r[1][1]) / m01,
    ];
    let lam = [r[2][0] - c01[0], r[2][1] - c01[1]];
    let rt = rho.map(|x| libm::sqrt(mur) * x);
    let lt = lam.map(|x| libm::sqrt(mul) * x);
    let a = rt[0] * rt[0] + rt[1] * rt[1];
    let b = lt[0] * lt[0] + lt[1] * lt[1];
    let i = a + b;
    let n = [
        (a - b) / i,
        2.0 * (rt[0] * lt[0] + rt[1] * lt[1]) / i,
        2.0 * (rt[0] * lt[1] - rt[1] * lt[0]) / i,
    ];
    let tau = 2.0 * core::f64::consts::PI;
    let theta = libm::atan2(n[1], n[0]).rem_euclid(tau);
    let phi = libm::acos(n[2].clamp(-1.0, 1.0));
    [theta, phi]
}

fn state_of(ic: &Ic<f64>) -> kernel::occupant::State<f64> {
    kernel::occupant::State {
        m: ic.m,
        r: ic.r,
        p: ic.p,
    }
}

/// The word `w` in its letters, `a = 0, A = 1, b = 2, B = 3` (payload §3), "ε" for the empty word and a trailing "…"
/// for a truncated one, whose retained prefix is not the reduced word.
pub fn spell(w: [u32; 4]) -> String {
    let mut out: String = kernel::word::fgw_decode(w)
        .map(|s| ['a', 'A', 'b', 'B'][(s & 3) as usize])
        .collect();
    if out.is_empty() {
        out.push('ε');
    }
    if kernel::payload::fgw_truncated(w) {
        out.push('…');
    }
    out
}

/// The sample of `trace` at the figure point `at`, the playhead at `playhead`, the horizon `horizon`: its fate is
/// decided once the playhead reaches the time the march ended at; an undecided march (cut short) has none.
pub fn of(trace: &Trace, at: [f64; 2], playhead: f64, horizon: f64) -> Sample {
    let end = trace.times.last().copied().unwrap_or(0.0);
    let name = trace
        .outcome
        .and_then(|o| display::name_of(o.state, o.detail))
        .map(str::to_owned);
    // A run that reached the horizon (bounded) was decided there, whatever the last boundary the march stood on.
    let t_end = trace
        .outcome
        .map(|o| if o.state == 1 { horizon } else { end });
    let decided = t_end.is_some_and(|t| playhead >= t);
    let e0 = rk45::energy(&state_of(&trace.ic64));
    let drift = trace
        .states
        .iter()
        .map(|s| ((rk45::energy(&state_of(s)) - e0) / e0).abs())
        .fold(0.0, crate::inspector::nan_max);
    Sample {
        at,
        ic: encode::<Defaults, f64>(&trace.ic64).z.z,
        start: Start::new(&trace.ic64, trace.degenerate),
        fate: name.filter(|_| decided),
        t_end: t_end.filter(|_| decided),
        ftle: None,
        e0,
        f2_word: trace.word.map(spell).unwrap_or_default(),
        substeps: trace.steps,
        min_separation: trace.closest,
        energy_drift: drift,
        path_t: end,
        shape: trace.states.iter().map(shape_of).collect(),
        bodies: std::array::from_fn(|k| trace.states.iter().map(|s| s.r[k]).collect()),
    }
}
