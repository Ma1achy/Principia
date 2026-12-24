//! The morph measurement: how a morph's quads are placed fastest without a visible error.
//!
//! **Routes.** Every sample decoded (`exact`); a patch whose slopes are differences across the quad, checked at nine
//! points (`across`, `engine::deep::morph`); a patch whose slopes are differences at the fixed step `ε^⅓` (`fixed`);
//! and one whose slopes are the chain rule's from the two ends' dual numbers (`chain`). The chain rule through the
//! blend is not built, and this measures what building it could give: its error with slopes extrapolated to about ten
//! digits, and a floor under its time, the two ends' dual decodes and the centre alone.
//!
//! **Criteria, written before the run**, over random quads of 16 × 16 samples at each level:
//! 1. every sample of a patched quad is within 1/32 of the distance between neighbouring samples of its exact decode,
//!    the largest component of each;
//! 2. two patched neighbours agree within 1/16 of that distance at every sample row's end on the edge they share;
//! 3. the fastest route whose patches hold 1 and 2 is taken, and where it refuses a quad the quad is `exact`.
//!
//! **The control**: slopes a hundredth too long must be refused, and must miss criterion 1 if they are not.

use std::hint::black_box;
use std::num::NonZeroUsize;
use std::time::Instant;

use engine::contract::sim_config::{Plane, SimConfig, Window};
use engine::deep::linearise::{assemble, components};
use engine::deep::morph::{cover, Probe};
use engine::deep::{delta, Linearised};
use engine::outcome_presets::Preset;
use engine::path::blend::{Blend, ChartLeaves, LatentLeaves, Pixel};
use engine::path::{BlendPath, Map, View};
use engine::quadtree::pow2;
use engine::quadtree::resolve::nan_max;
use kernel::chart::shape_sphere::{ShapeMap, ShapeSphere};
use kernel::generated::links::Defaults;
use kernel::slope::{exact, Components};

use super::{nan_min, within};
use crate::decode_f32_eps::SplitMix;

const SIDE: usize = 16;

/// The resolvers of the measured blends' ends.
pub type Ends = (
    LatentLeaves<Defaults>,
    ChartLeaves<ShapeSphere<f64>, Defaults>,
);

/// The latent plane at `s = 0`.
pub const A: Plane = Plane {
    z0: [0.3, 0.0, 0.1, -0.2, 0.05, 0.0, 0.4, -0.25],
    q1: [0.7, 0.2, 0.0, 0.1, 0.0, 0.0, 0.05, 0.0],
    q2: [0.037, 0.333, 0.111, -0.074, 0.0, 0.037, 0.0, 0.0],
};

/// Another, every block moved.
pub const B: Plane = Plane {
    z0: [-0.6, 0.45, -0.3, 0.25, 0.4, -0.15, -0.8, 0.6],
    q1: [0.1, -0.9, 0.2, 0.0, -0.1, 0.05, 0.3, 0.0],
    q2: [0.8, 0.1, 0.0, 0.2, 0.15, 0.0, -0.1, 0.4],
};

fn key(plane: Plane) -> SimConfig {
    let mut sim = Preset::LzEnergy.sim();
    sim.plane = plane;
    sim.chart.window = Window::SQUARE;
    sim
}

fn sphere() -> ShapeSphere<f64> {
    ShapeSphere {
        map: ShapeMap::Exponential,
        n0: [0.0, 1.0, 0.0],
        e1: [1.0, 0.0, 0.0],
        e2: [0.0, 0.0, 1.0],
        scale: 1.0,
        inertia: 1.0,
        phase: 0.0,
        z_mass: [0.0; 2],
        z_mom: [0.0; 4],
    }
}

/// The view of the shape sphere whose centre is `d` from its pole, in the tangent plane there.
fn sphere_view(d: [f64; 2]) -> View {
    let mut sim = key(A);
    sim.chart.window = Window {
        centre: d.map(|x| 0.5 * (1.0 + x)),
        half: [0.1; 2],
    };
    View::kernel(&sphere(), sim).expect("a registry chart")
}

/// The leaves of every measured blend.
pub fn ends() -> Ends {
    (
        LatentLeaves::new(),
        ChartLeaves::new(sphere()).expect("a registry chart"),
    )
}

fn between(a: View, b: View, s: f64) -> Blend {
    Blend::new(a, b, BlendPath::BlockLine, s).expect("a share in [0, 1]")
}

/// The blends measured: two planes; a plane and the sphere; one view with itself, the great circle's coincident case;
/// two views of the sphere opposite each other at `(½, ½)`; two whose blend is the collision of bodies 0 and 1 at
/// `(½, ½)`, where the frame turns at once; and a blend whose end is a blend.
pub fn blends() -> [(&'static str, Blend); 6] {
    let (a, b) = (View::latent(key(A)), View::latent(key(B)));
    // The point at angle 1 from the pole along (0.6, 0.8), and its opposite, at π − 1 the other way.
    let far = -(std::f64::consts::PI - 1.0);
    [
        ("two planes", between(a.clone(), b.clone(), 0.37)),
        (
            "plane to sphere",
            between(a.clone(), sphere_view([0.0; 2]), 0.37),
        ),
        ("one view with itself", between(a.clone(), a.clone(), 0.37)),
        (
            "opposite shapes",
            between(
                sphere_view([0.6, 0.8]),
                sphere_view([0.6 * far, 0.8 * far]),
                0.37,
            ),
        ),
        (
            "through a collision",
            between(
                sphere_view([-1.0, 0.0]),
                sphere_view([-1.0 - (std::f64::consts::FRAC_PI_2 - 1.0) / 0.37, 0.0]),
                0.37,
            ),
        ),
        (
            "blend of a blend",
            between(View::blend(between(a, b.clone(), 0.3)), b, 0.6),
        ),
    ]
}

/// The exact components at an address.
fn full(blend: &Blend, ends: &Ends, at: [f64; 2]) -> Result<Components, String> {
    match blend.decode(ends, at) {
        Ok(Pixel::State { decoded, .. }) => Ok(components(&decoded.ic)),
        other => Err(format!("no system at {at:?}: {other:?}")),
    }
}

fn largest(a: &Components, b: &Components) -> f64 {
    a.iter()
        .zip(b)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, nan_max)
}

/// The slopes at `at` by a central difference of `step`.
fn differenced(
    blend: &Blend,
    ends: &Ends,
    at: [f64; 2],
    step: f64,
) -> Result<[Components; 2], String> {
    let column = |d: [f64; 2]| -> Result<Components, String> {
        let (x1, x0) = (
            full(blend, ends, [at[0] + d[0], at[1] + d[1]])?,
            full(blend, ends, [at[0] - d[0], at[1] - d[1]])?,
        );
        Ok(core::array::from_fn(|k| (x1[k] - x0[k]) / (2.0 * step)))
    };
    Ok([column([step, 0.0])?, column([0.0, step])?])
}

/// Over a quad's samples about `centre`, over the smaller distance between neighbours: the largest miss of `patch`, and
/// how rough the exact decode itself is, the largest departure of a sample from the mean of the two beside it in its
/// row. A smooth map's is its curvature over one sample, 1/64 of the patch's error at the edge; anything more is f64's
/// rounding.
pub fn miss(
    blend: &Blend,
    ends: &Ends,
    centre: [f64; 2],
    patch: &Linearised,
) -> Result<[f64; 2], String> {
    let mut exact = Vec::with_capacity(SIDE * SIDE);
    let mut worst = 0.0f64;
    for i in 0..SIDE * SIDE {
        let d = delta(patch.half, [SIDE; 2], i);
        let x = full(blend, ends, [centre[0] + d[0], centre[1] + d[1]])?;
        worst = nan_max(worst, largest(&components(&patch.at(d).ic), &x));
        exact.push(x);
    }
    let mut step = f64::INFINITY;
    for i in 0..SIDE * SIDE {
        if i % SIDE + 1 < SIDE {
            step = nan_min(step, largest(&exact[i], &exact[i + 1]));
        }
        if i / SIDE + 1 < SIDE {
            step = nan_min(step, largest(&exact[i], &exact[i + SIDE]));
        }
    }
    let rough = exact
        .chunks(SIDE)
        .flat_map(|row| row.windows(3))
        .map(|w| largest(&w[1], &core::array::from_fn(|k| 0.5 * (w[0][k] + w[2][k]))))
        .fold(0.0, nan_max);
    Ok([worst / step, rough / step])
}

/// The largest gap of two patched neighbours, `b` to the right of `a`, along their shared edge, over the smaller
/// distance between `a`'s samples.
pub fn seam(a: &Linearised, b: &Linearised) -> f64 {
    let step = [0, 1]
        .map(|k| largest(&a.slopes[k], &[0.0; 15]) * 2.0 * a.half[k] / SIDE as f64)
        .into_iter()
        .fold(f64::INFINITY, nan_min);
    (0..SIDE)
        .map(|y| {
            let v = delta(a.half, [SIDE; 2], y * SIDE)[1];
            largest(
                &components(&a.at([a.half[0], v]).ic),
                &components(&b.at([-b.half[0], v]).ic),
            )
        })
        .fold(0.0, nan_max)
        / step
}

/// A blend's quads at one level.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tally {
    /// The quads drawn, and those `across` patched.
    pub quads: usize,
    pub patched: usize,
    /// The worst miss of a patched quad: `[across, fixed, chain]`.
    pub miss: [f64; 3],
    /// The roughest exact decode of a patched quad.
    pub rough: f64,
    /// The worst gap on a shared edge of two patched quads.
    pub seam: f64,
    /// The quads the slopes a hundredth too long were let through on, and their least miss where they are taken anyway.
    pub fooled: usize,
    pub wrong: f64,
}

/// The tally of `quads` random quads of `blend` at `level`.
pub fn tally(blend: &Blend, ends: &Ends, level: i32, quads: usize) -> Result<Tally, String> {
    let mut rng = SplitMix::new(level as u64 ^ 0x6d6f_7270);
    let half = [pow2(-(level + 1)); 2];
    let mut t = Tally {
        wrong: f64::INFINITY,
        ..Tally::default()
    };
    while t.quads < quads {
        // Off the last column, whose right neighbour is off the frame.
        let mut cell = || (rng.next_u64() >> (64 - level)) as f64;
        let (i, j) = (cell(), cell());
        if (i + 1.0) * 2.0 * half[0] >= 1.0 {
            continue;
        }
        let centre = [(2.0 * i + 1.0) * half[0], (2.0 * j + 1.0) * half[1]];
        t.quads += 1;
        let size = [SIDE; 2];
        let Ok(probe) = Probe::of(blend, ends, centre, half) else {
            continue;
        };
        let slopes = probe.slopes();
        let Ok(across) = probe.admit(slopes, size) else {
            continue;
        };
        t.patched += 1;
        let with = |s: [Components; 2]| {
            assemble(probe.centre, s, half).map_err(|e| format!("{centre:?}: {e:?}"))
        };
        // Richardson's from two steps: `(4·D(g) − D(2g))/3`.
        let g = pow2(-11);
        let (d1, d2) = (
            differenced(blend, ends, centre, g)?,
            differenced(blend, ends, centre, 2.0 * g)?,
        );
        let chain = [0, 1].map(|a| core::array::from_fn(|k| (4.0 * d1[a][k] - d2[a][k]) / 3.0));
        let fixed = differenced(blend, ends, centre, f64::EPSILON.cbrt())?;
        for (most, p) in t.miss.iter_mut().zip([across, with(fixed)?, with(chain)?]) {
            let [off, rough] = miss(blend, ends, centre, &p)?;
            *most = nan_max(*most, off);
            t.rough = nan_max(t.rough, rough);
        }
        let long = slopes.map(|c| c.map(|x| 1.01 * x));
        t.fooled += usize::from(probe.admit(long, size).is_ok());
        t.wrong = nan_min(t.wrong, miss(blend, ends, centre, &with(long)?)?[0]);
        let next = [centre[0] + 2.0 * half[0], centre[1]];
        if let Ok(p) = Probe::of(blend, ends, next, half) {
            if let Ok(right) = p.admit(p.slopes(), size) {
                t.seam = nan_max(t.seam, seam(&across, &right));
            }
        }
    }
    Ok(t)
}

impl Tally {
    /// The criteria `across` misses.
    pub fn misses(&self) -> Vec<String> {
        let mut out = Vec::new();
        if !within(self.miss[0], 1.0 / 32.0) {
            out.push(format!("a sample is {:.3e} of a step off", self.miss[0]));
        }
        if !within(self.seam, 1.0 / 16.0) {
            out.push(format!("an edge is {:.3e} of a step open", self.seam));
        }
        if self.fooled > 0 || self.wrong.is_nan() || self.wrong <= 1.0 / 32.0 {
            out.push("VOID: a wrong slope passes".to_owned());
        }
        out
    }
}

/// The median time of `f` over 201 runs, in microseconds.
fn time(mut f: impl FnMut()) -> f64 {
    let mut us: Vec<f64> = (0..201)
        .map(|_| {
            let start = Instant::now();
            f();
            start.elapsed().as_secs_f64() * 1e6
        })
        .collect();
    us.sort_by(f64::total_cmp);
    us[100]
}

/// The microseconds a quad takes on one thread: `[exact, across, fixed, chain's floor]`, records written,
/// and of writing a patch's records alone, which each route pays, mostly the builder's thread starting. `fixed` has
/// the checks `across` has, or it is not known to hold; the floor has none, and counts a nested end as one leaf.
fn times(blend: &Blend, ends: &Ends) -> Result<[f64; 5], String> {
    let (level, size, one) = (21, [SIDE; 2], NonZeroUsize::MIN);
    let half = [pow2(-(level + 1)); 2];
    let centre = [half[0] * 1234567.0, half[1] * 2345679.0];
    let probe = Probe::of(blend, ends, centre, half).map_err(|e| format!("{e:?}"))?;
    let patch = probe
        .admit(probe.slopes(), size)
        .map_err(|e| format!("{e:?}"))?;
    let expand = |p: &Linearised| black_box(engine::deep::table(p, size, one));
    let exact_us = time(|| {
        let n = SIDE * SIDE;
        let words = engine::forward_table::build_with(n, one, |i| {
            let d = delta(half, size, i);
            match blend.decode(ends, [centre[0] + d[0], centre[1] + d[1]]) {
                Ok(Pixel::State { decoded, .. }) => Ok(decoded.ic),
                _ => Err(()),
            }
        });
        black_box(words.is_ok());
    });
    let across = time(|| {
        black_box(cover(blend, ends, centre, half, size, one).is_ok());
    });
    let fixed = time(|| {
        let p = Probe::of(blend, ends, centre, half);
        let s = differenced(blend, ends, centre, f64::EPSILON.cbrt());
        if let (Ok(p), Ok(s)) = (p, s) {
            if let Ok(p) = p.admit(s, size) {
                expand(&p);
            }
        }
    });
    let duals = |view: &View, at: [f64; 2]| match &view.map {
        Map::Latent => {
            let plane = &view.sim.plane;
            let chart = kernel::chart::Latent {
                z0: plane.z0,
                q1: plane.q1,
                q2: plane.q2,
            };
            black_box(exact::<Defaults, _>(&chart, at[0], at[1]));
        }
        _ => {
            let [u, v] = view.sim.chart.window.at(at[0], at[1]);
            black_box(exact::<Defaults, _>(&sphere(), u, v));
        }
    };
    let chain = time(|| {
        duals(&blend.a, centre);
        duals(&blend.b, centre);
        black_box(blend.decode(ends, centre).is_ok());
        expand(&patch);
    });
    let write = time(|| {
        expand(&patch);
    });
    Ok([exact_us, across, fixed, chain, write])
}

/// The measurement over `quads` quads a blend and level, as two tables.
pub fn measure(quads: usize) -> Result<String, String> {
    let ends = ends();
    let mut out = String::from("| morph | level | quads patched | miss of a step: across | fixed | chain | the exact decode's roughness | widest seam | 1 % long slopes: let through, least miss | verdict |\n|---|---|---|---|---|---|---|---|---|---|\n");
    for (name, blend) in blends() {
        for level in [8, 11, 14, 18, 21, 25, 30, 35, 40] {
            let t = tally(&blend, &ends, level, quads)?;
            let wrong = t.misses();
            out.push_str(&format!(
                "| {name} | {level} | {} of {} | {:.2e} | {:.2e} | {:.2e} | {:.2e} | {:.2e} | {}, {:.2e} | {} |\n",
                t.patched,
                t.quads,
                t.miss[0],
                t.miss[1],
                t.miss[2],
                t.rough,
                t.seam,
                t.fooled,
                t.wrong,
                if t.patched == 0 {
                    "nothing patched".to_owned()
                } else if wrong.is_empty() {
                    "PASS".to_owned()
                } else {
                    format!("missed: {}", wrong.join("; "))
                }
            ));
        }
    }
    out.push_str("\n| morph | µs a quad, one thread: exact | across, checked | fixed, checked | chain's floor, unchecked | of each: starting the builder's thread and writing the records |\n|---|---|---|---|---|---|\n");
    for (name, blend) in blends() {
        let [e, a, f, c, w] = times(&blend, &ends)?;
        out.push_str(&format!(
            "| {name} | {e:.1} | {a:.1} | {f:.1} | {c:.1} | {w:.1} |\n"
        ));
    }
    Ok(out)
}
