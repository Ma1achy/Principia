//! Resolving a pixel against its chart's declared edges, then decoding the resolved point on its sheet.
//!
//! A chart that implements [`EdgeResolve`] shows what its edges declare past `[0,1]²`; a pixel inside the square is
//! decoded at its own point, the bits the chart's own decode gives.

use super::table::{declared, EXPONENTIAL};
use super::{clamp, unfold, wrap, Count, Kind, Resolved};
use kernel::chart::invariant::InvariantChart;
use kernel::chart::{Chart, InvariantLE, InvariantLK, ShapeMap, ShapeSphere};
use kernel::decode::Decoded;
use kernel::generated::links::Defaults;

/// The view's per-edge override and the tilt's exact condition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Control {
    /// A kind the view asks for on each edge, `[axis][side]`; one the edge does not allow is ignored.
    pub over: [[Option<Kind>; 2]; 2],
    /// `[N_a = 0, N_b = 0]`, decided on the stored tilt angles ([`kernel::chart::TiltSpec::normal_zero`]).
    pub normal_zero: [bool; 2],
}

impl Default for Control {
    fn default() -> Self {
        Control {
            over: [[None; 2]; 2],
            normal_zero: [true, true],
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
                wrap::exponential(at, self.scale, kind, c.normal_zero)
            }
        };
        let shown = if r.count == Count::Blank { at } else { r.at };
        (self.decode::<Defaults, f64>(shown[0], shown[1]), r)
    }
}
