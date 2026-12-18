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
use crate::contract::stain::graph::{Occupant, StainGraph};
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

/// The CPU twin of `chart_position_place` (the block [`block`] places) on the view chart of `sim`: the target's
/// projection of `(m, r, p)` at f32 under the default links, as the fragment's generated projection runs it, and the
/// side each axis left by from the encode's clamped controls. None where the view chart has no fragment projection.
pub fn place(sim: &SimConfig, m: [f32; 3], r: [[f32; 2]; 3], p: [[f32; 2]; 3]) -> Option<Placed> {
    use kernel::decode::Ic;
    use kernel::encode::{encode, project::project};
    use kernel::generated::links::Defaults;
    let target = Target::of_code(view_target(sim).code)?;
    let e = encode::<Defaults, f32>(&Ic { m, r, p });
    // Tolerance 0, as the fragment's projection runs it.
    let (projected, sides) = match (target, Held::of(sim).ok()?) {
        (Target::Latent, _) => {
            let (c, _) = latent_home(sim)?;
            let clamped = e.report.clamped_controls & 0xff;
            let sides = sides(clamped, &e.z.z, &c.q1, &c.q2);
            (project::<Defaults, f32, _>(&c, &e, 0.0), sides)
        }
        (Target::InvariantLE, Held::InvariantLe(c)) => {
            (project::<Defaults, f32, _>(&c.chart, &e, 0.0), [0.0; 2])
        }
        (Target::MassSimplex, Held::MassSimplex(c)) => {
            (project::<Defaults, f32, _>(&c.chart, &e, 0.0), [0.0; 2])
        }
        _ => return None,
    };
    Some(Placed {
        point: projected.point,
        leaves: projected.leaves,
        sides,
    })
}

/// The settings of the Chart position source feeding `g`'s colour node, as the drawn graph holds them (the host's
/// `view` included), and the node's View frame window; none where `g` has no Chart position source.
pub fn settings_of(g: &StainGraph) -> Option<Settings> {
    use crate::contract::legend::drawn::{node_window, one};
    let named = |test: fn(&str) -> bool| {
        g.nodes()
            .find(|n| matches!(&n.occupant, Occupant::Named(name) if test(name)))
    };
    let source = named(is_source)?;
    let read = |name: &str, or: f64| one(g, source, name, or) as u32;
    Some(Settings {
        target: read("target", f64::from(TARGET_VIEW)),
        view: read("view", 0.0),
        leaving: if read("leaving", 0.0) == Leaving::None as u32 {
            Leaving::None
        } else {
            Leaving::Clamp
        },
        after_end: read("after_end", 0.0) != 0,
        frame: if read("frame", 0.0) == Frame::View as u32 {
            Frame::View
        } else {
            Frame::Chart
        },
        window: named(is_colour).map_or(Settings::default().window, |n| node_window(g, n)),
        mirror: read("mirror", 0.0) != 0,
    })
}

/// Where the hovered system is now on the legend's block ([`legend::mark`]): the source's field of the sample's read
/// side state `s` with the masses `m`, as the fragment forms it from the same record, the view chart of `sim` its
/// target. None where `g` draws no Chart position.
pub fn mark(
    g: &StainGraph,
    sim: &SimConfig,
    s: &kernel::payload::SimState,
    m: [f32; 3],
) -> Option<legend::Mark> {
    let settings = settings_of(g)?;
    let sample = Sample {
        state: s.state,
        // The real draw binds no chart classification yet, so no sample is forbidden: the decode is the test.
        forbidden: false,
        n: s.n,
    };
    let (r, p) = mirrored(&settings, &sample, s.r, s.p);
    let f = match (resolve(settings.target, settings.view), place(sim, m, r, p)) {
        // The view chart has no projection here, so the fragment's `chart_position_place` gives none: drawn blank.
        (Resolved::Chart(_), None) => [0.0, 0.0, 0.0, code(Status::Blank, Quotient::Plane)],
        (_, placed) => field(
            &settings,
            &sample,
            &placed.unwrap_or(Placed {
                point: [0.0; 2],
                leaves: false,
                sides: [0.0; 2],
            }),
        ),
    };
    Some(legend::mark(f))
}
