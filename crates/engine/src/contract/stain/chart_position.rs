//! Chart position in the app (state map SM1, SM2, SM7): the source's parts the render crate holds
//! (`render::chart_position`), and what the host gives it from the view: the view chart's target code, which the
//! source's `view` parameter holds, the target chart's decode uniform, which its projection reads, and the view's
//! window, which the View frame reads.
//!
//! **The latent target is the view's plane at its home scale.** The key's plane `z₀ + (2u − 1)q₁ + (2v − 1)q₂` is the
//! view: a pan moves `z₀` and a zoom scales `q₁`, `q₂`. Projected onto it, a system's `(u, v)` would move with every pan,
//! and the Chart frame would not be absolute. So the target is the same plane, through the point of it nearest the
//! origin, along the unit directions of `q₁` and `q₂` scaled to the latent chart's home half-range
//! ([`LATENT_HOME_HALF`], SM6's κ = 3): its `tanh(2u − 1)` is SM6's `tanh(z/κ)` on an axis-aligned plane, the same in
//! every view of the plane, and the view's window is a rectangle in it.

pub use render::chart_position::*;

use kernel::chart::{Latent, Mapping};
use kernel::stage::decode::UniformChart;

use crate::contract::sim_config::SimConfig;
use crate::decode_dispatch::{held_uniforms, uniform_words};
use crate::field::chart::Held;

/// Whether the shipped source `name` is a Chart position source: its file calls the target's projection ([`PLACE_FN`]).
/// Asked of the registry by what the file says, never by a spelling of its name.
pub fn is_source(name: &str) -> bool {
    render::registry::named(render::assemble::Kind::Source, name).is_ok_and(|e| projects(&e.source))
}

/// Whether the shipped map `name` is Chart position's colour node, the one that reads the View frame's window: its file
/// defines the colour slot ([`SLOT_FN`]). Asked of the registry by what the file says, never by a spelling of its name.
pub fn is_colour(name: &str) -> bool {
    render::registry::named(render::assemble::Kind::Map, name).is_ok_and(|e| slots(&e.source))
}

/// `chart`'s decode uniform as words: its rows, then the flags and energy rows, which the projection does not read.
pub fn words<C: UniformChart>(chart: &C) -> [u32; UNIFORM_WORDS] {
    let w = uniform_words(&held_uniforms(chart, 0, None, None));
    let mut out = [0; UNIFORM_WORDS];
    for (o, v) in out.iter_mut().zip(w) {
        *o = v;
    }
    out
}

/// What the host gives a Chart position node from the view.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewProjection {
    /// The view chart's target code ([`Target::code`]); 0 where the fragment has no projection for it.
    pub code: u32,
    /// The target chart's decode uniform; none where there is no projection.
    pub words: Option<[u32; UNIFORM_WORDS]>,
    /// The view's window in the target's chart units: centre `(x, y)`, then half-widths, up and right `+s`.
    pub window: [f32; 4],
}

fn dot(a: &[f64; 8], b: &[f64; 8]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// The coefficients `(a, b)` of `d`'s least-squares fit `a·e₁ + b·e₂`; none where the directions are parallel.
fn fit(d: &[f64; 8], e1: &[f64; 8], e2: &[f64; 8]) -> Option<[f64; 2]> {
    let (g11, g12, g22) = (dot(e1, e1), dot(e1, e2), dot(e2, e2));
    let det = g11 * g22 - g12 * g12;
    if det.abs() <= f64::EPSILON * g11 * g22 || det == 0.0 {
        return None;
    }
    let (r1, r2) = (dot(d, e1), dot(d, e2));
    Some([(g22 * r1 - g12 * r2) / det, (g11 * r2 - g12 * r1) / det])
}

/// The latent target of the view's plane (the module's note), and the view's window in its units; none for a plane
/// whose directions are zero or parallel.
pub fn latent_home(sim: &SimConfig) -> Option<(Latent<f32>, [f32; 4])> {
    let p = &sim.plane;
    let (n1, n2) = (dot(&p.q1, &p.q1).sqrt(), dot(&p.q2, &p.q2).sqrt());
    if !(n1 > 0.0 && n2 > 0.0) {
        return None;
    }
    let k = LATENT_HOME_HALF;
    let e1 = p.q1.map(|x| x / n1 * k);
    let e2 = p.q2.map(|x| x / n2 * k);
    // The plane's point nearest the origin: z₀ less its fit in the plane.
    let [a, b] = fit(&p.z0, &e1, &e2)?;
    let home: [f64; 8] = std::array::from_fn(|i| p.z0[i] - a * e1[i] - b * e2[i]);
    // z₀ is (a, b) from the home origin, so the view's centre is u = (a + 1)/2; the view spans z₀ ± q₁, |q₁|/k in a.
    let window = [(a + 1.0) / 2.0, (b + 1.0) / 2.0, n1 / k / 2.0, n2 / k / 2.0].map(|x| x as f32);
    let narrow = |v: [f64; 8]| v.map(|x| x as f32);
    Some((
        Latent {
            z0: narrow(home),
            q1: narrow(e1),
            q2: narrow(e2),
        },
        window,
    ))
}

/// The view chart of `sim` as a Chart position target ([`ViewProjection`]).
pub fn view_target(sim: &SimConfig) -> ViewProjection {
    let identity = [0.5f32, 0.5, 0.5, 0.5];
    let none = ViewProjection {
        code: 0,
        words: None,
        window: identity,
    };
    let of = |t: Target, words: [u32; UNIFORM_WORDS], window: [f32; 4]| ViewProjection {
        code: t.code(),
        words: Some(words),
        window,
    };
    match Held::of(sim) {
        Ok(Held::Latent(_)) => match latent_home(sim) {
            Some((c, window)) => of(Target::Latent, words(&c), window),
            None => none,
        },
        // The plan is unclear here (where the view's window sits on a chart whose window is its own parameters);
        // chose the chart's own square as the View frame's window there, because these charts hold no pan in the key.
        // Don't drop the guards: a tilted view, or a linear axis, puts a pixel off the bare chart's (u, v), so the
        // View frame would draw a system where the view does not show it.
        Ok(Held::InvariantLe(c)) if c.tilt.is_none() && c.mapping == [Mapping::Warped; 2] => {
            of(Target::InvariantLE, words(&c.chart), identity)
        }
        Ok(Held::MassSimplex(c)) if c.tilt.is_none() => {
            of(Target::MassSimplex, words(&c.chart), identity)
        }
        _ => none,
    }
}
