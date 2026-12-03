//! Resolving a pixel against its chart's declared edges, then decoding the resolved point on its sheet.
//!
//! A chart that implements [`EdgeResolve`] shows what its edges declare past `[0,1]²`; a pixel inside the square is
//! decoded at its own point, the bits the chart's own decode gives.

use super::table::{declared, EXPONENTIAL};
use super::{clamp, saturate, unfold, wrap, Count, Kind, Resolved, Sheet};
use kernel::chart::burrau::RestBlocks;
use kernel::chart::invariant::InvariantChart;
use kernel::chart::mass_simplex::{masses as simplex_masses, system};
use kernel::chart::{Chart, InvariantLE, InvariantLK, MassSimplex, ShapeMap, ShapeSphere};
use kernel::decode::{decode_with, Decoded, Latent};
use kernel::generated::links::Defaults;

/// The view's per-edge override and the tilt's exact condition.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Control {
    /// A kind the view asks for on each edge, `[axis][side]`; one the edge does not allow is ignored.
    pub over: [[Option<Kind>; 2]; 2],
    /// `[N_a = 0, N_b = 0]`, decided on the stored tilt angles ([`kernel::chart::TiltSpec::normal_zero`]).
    pub normal_zero: [bool; 2],
    /// The tilt's normal `(N_a, N_b, N_d)`, which decides the repeat map's level line where no component is zero.
    pub normal: Option<wrap::Normal>,
}

impl Default for Control {
    fn default() -> Self {
        Control {
            over: [[None; 2]; 2],
            normal_zero: [true, true],
            normal: None,
        }
    }
}

/// A chart whose pixels past an edge decode what the edge declares.
pub trait EdgeResolve {
    /// The pixel at `at` after its edges, and its decode at the resolved point on the resolved sheet. A blank pixel
    /// is decoded at its own point: read [`Resolved::count`] first.
    fn resolve_decode(&self, at: [f64; 2], control: &Control) -> (Decoded<f64>, Resolved);
}

/// The kind in force on edge `[axis][side]` of chart `name`: the override where the edge allows it, else its default.
fn kind_of(name: &str, axis: usize, side: usize, control: &Control) -> Kind {
    let edge = declared(name).expect("a registry chart")[axis][side];
    edge.kind(control.over[axis][side]).unwrap_or(edge.default)
}

/// The side of `x` past `[0,1]`: 0 below, 1 above.
fn side(x: f64) -> usize {
    usize::from(x > 1.0)
}

/// How much a count withholds from the area statistics: blank most, a system least.
fn rank(c: Count) -> u8 {
    match c {
        Count::Blank => 4,
        Count::Clamped => 3,
        Count::Repeat => 2,
        Count::Saturated => 1,
        Count::System => 0,
    }
}

fn invariant<C: InvariantChart<Param = f64>>(
    chart: &C,
    name: &str,
    at: [f64; 2],
    c: &Control,
) -> (Decoded<f64>, Resolved) {
    let mut r = unfold::resolve(at, 0, kind_of(name, 0, side(at[0]), c), c.normal_zero);
    if r.count == Count::Blank {
        return (own(chart, at), r);
    }
    if !(0.0..=1.0).contains(&at[1]) {
        let t = clamp::to_range(
            r.at,
            [(None, None), (Some(0.0), Some(1.0))],
            kind_of(name, 1, side(at[1]), c),
        );
        if t.applied.is_some() {
            if t.count == Count::Blank {
                return (own(chart, at), Resolved::blank(at));
            }
            r.at = t.at;
            r.applied = t.applied;
            if rank(t.count) > rank(r.count) {
                r.count = t.count;
            }
        }
    }
    (unfold::decode(chart, &r), r)
}

fn own<C: InvariantChart<Param = f64>>(chart: &C, at: [f64; 2]) -> Decoded<f64> {
    chart.decode::<Defaults, f64>(at[0], at[1])
}

impl EdgeResolve for InvariantLE<f64> {
    fn resolve_decode(&self, at: [f64; 2], c: &Control) -> (Decoded<f64>, Resolved) {
        invariant(self, "InvariantLE", at, c)
    }
}

impl EdgeResolve for InvariantLK<f64> {
    fn resolve_decode(&self, at: [f64; 2], c: &Control) -> (Decoded<f64>, Resolved) {
        invariant(self, "InvariantLK", at, c)
    }
}

impl EdgeResolve for ShapeSphere<f64> {
    fn resolve_decode(&self, at: [f64; 2], c: &Control) -> (Decoded<f64>, Resolved) {
        let r = match self.map {
            ShapeMap::Spherical => wrap::spherical(
                at,
                wrap::Fold {
                    s: kind_of("ShapeSphere", 0, side(at[0]), c),
                    t: kind_of("ShapeSphere", 1, side(at[1]), c),
                    normal_zero: c.normal_zero,
                },
            ),
            ShapeMap::Exponential => {
                let over = c.over[0][0];
                let kind = EXPONENTIAL.kind(over).unwrap_or(EXPONENTIAL.default);
                wrap::exponential_at(at, self.scale, kind, c.normal_zero, c.normal)
            }
        };
        let shown = if r.count == Count::Blank { at } else { r.at };
        (self.decode::<Defaults, f64>(shown[0], shown[1]), r)
    }
}

/// The simplex's masses at `(u, v)` outside the square along one axis, `axis` the coordinate that is past it and the
/// other held where the pixel is (inside `[0,1]` for a pixel past one edge only).
///
/// At a fixed other coordinate the buffered masses are affine in the outward distance `p` from the edge, `m(p) = m_e +
/// b·p`, which is the case [`saturate::affine_band`] and [`saturate::affine_masses`] squash.
fn simplex_past(
    eps: f64,
    at: [f64; 2],
    axis: usize,
    sigma: f64,
    kind: Kind,
) -> (Resolved, [f64; 3]) {
    let edge = if sigma > 0.0 { 1.0 } else { 0.0 };
    let along = |x: f64| {
        let mut q = at;
        q[axis] = x;
        simplex_masses(eps, q[0], q[1])
    };
    let m_e = along(edge);
    let step = along(edge + sigma);
    let b: [f64; 3] = core::array::from_fn(|i| step[i] - m_e[i]);
    let p = sigma * (at[axis] - edge);
    let Some((p_s, p0)) = saturate::affine_band(m_e, b, eps, saturate::Band::First) else {
        return (Resolved::own(at), along(at[axis]));
    };
    let sq = saturate::Squash {
        sigma: 1.0,
        p_s,
        p0,
    };
    match (kind, sq.at(p)) {
        (Kind::Saturate, Some(s)) => (
            Resolved {
                at,
                sheet: Sheet::One,
                applied: Some(Kind::Saturate),
                count: Count::Saturated,
            },
            saturate::affine_masses(m_e, b, p0, s.remaining),
        ),
        (Kind::Saturate, None) => (
            Resolved {
                at,
                sheet: Sheet::One,
                applied: Some(Kind::Affine),
                count: Count::System,
            },
            along(at[axis]),
        ),
        _ => (Resolved::own(at), along(at[axis])),
    }
}

impl EdgeResolve for MassSimplex<f64> {
    fn resolve_decode(&self, at: [f64; 2], c: &Control) -> (Decoded<f64>, Resolved) {
        let eps = self.eps_m;
        let decode_masses = |m: [f64; 3]| {
            let sys = system(self.nu0, m);
            decode_with(&mut RestBlocks::new(sys), &Latent::new([0.0; 8]))
        };
        let out = |x: f64| !(0.0..=1.0).contains(&x);
        if !out(at[0]) && !out(at[1]) {
            return (
                self.decode::<Defaults, f64>(at[0], at[1]),
                Resolved::own(at),
            );
        }
        // Past an edge on each axis: the axis whose outward distance is larger acts and the other is held at its nearest
        // edge value (so a corner shows a seam on the diagonal, where the acting axis changes); the plan is unclear here; chose that so a corner pixel shows one edge's squash, not a product of two.
        let dist = |a: usize| (at[a] - at[a].clamp(0.0, 1.0)).abs();
        let axis = usize::from(dist(1) > dist(0));
        let mut held = at;
        held[1 - axis] = at[1 - axis].clamp(0.0, 1.0);
        let sigma = if at[axis] > 1.0 { 1.0 } else { -1.0 };
        let kind = kind_of("MassSimplex", axis, side(at[axis]), c);
        match kind {
            Kind::Blank => (
                self.decode::<Defaults, f64>(at[0], at[1]),
                Resolved::blank(at),
            ),
            Kind::Clamp => {
                let r = clamp::to_range(at, [(Some(0.0), Some(1.0)); 2], kind);
                (self.decode::<Defaults, f64>(r.at[0], r.at[1]), r)
            }
            _ => {
                let (r, m) = simplex_past(eps, held, axis, sigma, kind);
                (decode_masses(m), Resolved { at, ..r })
            }
        }
    }
}
