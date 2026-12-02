//! Placement: `place(state, chart) → { point, sheet, residual, route, status }`, the one function for "which chart point
//! shows this state, and how far off is it" (design `principia_chart_composition.md` § 10.6). Chart position, the traces,
//! the marks, the symmetry filter's partner check and the lock's re-solve all call it; none has a copy.
//!
//! **Two routes, chosen by the chart** ([`Place`], never by the caller):
//! - [`Route::Encode`], for a chart that has an inverse ([`Leaving`], which says which latent controls its shown axes
//!   read): the encode read on the shown axes ([`super::by_kind`]), the hidden coordinates giving the off-slice
//!   distance.
//! - [`Route::Nearest`], for every other chart, every blend among them ([`Nearest`]): the chart point whose decoded state
//!   is nearest the state, found by the lock's solver ([`crate::chart::lock_solve`]) on the chart's own f64 forward map,
//!   from the caller's seeds (a trace's previous sample, a lock's previous centre, the backwards table's answer).
//!
//! **The metric, one for both routes and the lock's re-solve.** "Nearest" and `residual` are measured on the nine
//! block coordinates `(μ₁, μ₂, n̂, p_ρ, p_λ)` of the canonical `I = 1` state ([`blocks`]), Euclidean. They carry no
//! gauge: the canonical state's rotation jumps where `ρ = 0`, and a distance on the fifteen `(m, r, p)` words would
//! count that jump. The backwards table and the blend's fold indicator measure in the same coordinates.
//!
//! **The state is signed.** It is canonicalised without a mirror step ([`crate::canon`]), so a state and its mirror
//! image are two states ([`Reading::Signed`]). [`Reading::MirrorIdentified`] folds the lower half onto the upper
//! (`n_w → |n_w|`, with the momenta's `y` components following): a declared option of the call, off by default.
//!
//! **Status.** [`Status::Placed`]: the solve converged (on the image, `residual` is at most the lock's tolerance; off
//! it, `residual` is the projection distance, never an error); [`Status::IllConditioned`]: converged where `JᵀJ` is
//! below the conditioning floor; [`Status::Left`]: the encode route's clamp rule (a latent control a shown axis reads
//! was clamped, SM5), or a solve that did not converge. Off the image a state is `Placed` whatever its residual.
//!
//! **Folds.** Where more than one converged point lies within the lock's tolerance of the least residual, every such
//! point is returned ([`Placement::points`]), the nearest first, and the consumer applies its own rule.
//!
//! The plan is unclear here (the metric "nearest" is measured in is owed by this task, starting from the mass-weighted
//! metric on the `I = 1` state); chose the block coordinates' Euclidean metric because the lock's re-solve, the
//! backwards table and the fold indicator already measure in it, so `place` cannot give "nearest" a second meaning, and
//! it carries no rotation gauge.
//!
//! Host-only: the SPIR-V build does not take this module.

use spirv_std::num_traits::Float;

use super::by_kind::{ByKind, Coord};
use super::{encode_at, SimplexClamp};
use crate::canon;
use crate::chart::lock_solve::{self, Criterion, Failure, Map, Spec, Status as Solve, Target};
use crate::chart::{Latent, MassSimplex, ShapeSphere, ValidationResult};
use crate::decode::invariant::{state_sheet, Sheet};
use crate::decode::mass::from_masses;
use crate::decode::Ic;
use crate::generated::links::{LinkParams, LinkReal, Selection};
use crate::real::IeeeBits;
use crate::shape::shape;
use crate::Real;

/// The nine block coordinates `(μ₁, μ₂, n̂, p_ρ, p_λ)` of a canonical state: `μₖ = ln(mₖ/m₀)`, the signed shape-sphere
/// point, and the body-frame Jacobi momenta (`p_λ = p₂`, `p_ρ = p₁ + (m₁/M₀₁)p₂`). The one source of the backwards
/// table's key and the blend's blocks.
#[inline]
pub fn blocks<R: LinkReal + IeeeBits + Float>(ic: &Ic<R>) -> [R; 9] {
    let [m0, m1, m2] = ic.m;
    let w1 = m1 / from_masses(ic.m).m01;
    let p2 = ic.p[2];
    let n = shape(ic.r, ic.m);
    [
        Real::logarithm(m1) - Real::logarithm(m0),
        Real::logarithm(m2) - Real::logarithm(m0),
        n[0],
        n[1],
        n[2],
        ic.p[1][0] + w1 * p2[0],
        ic.p[1][1] + w1 * p2[1],
        p2[0],
        p2[1],
    ]
}

/// How a state is read before it is placed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Reading {
    /// The signed state: the canonical form with no mirror step. The default.
    #[default]
    Signed,
    /// The lower half folded onto the upper: a declared option, for a view that quotients the mirror.
    MirrorIdentified,
}

/// The state `ic` as `reading` has it: itself under [`Reading::Signed`] (the encode canonicalises it, `C` with no mirror
/// step), and under [`Reading::MirrorIdentified`] its mirror image `(x, y) → (x, −y)` where the canonical form has
/// `n_w < 0`. Don't canonicalise here: the encode does, and `C` of a canonical state is not bit for bit that state.
/// Don't apply the mirror to a later state under [`Reading::Signed`]: a trajectory through a syzygy changes half
/// there, and its place jumps.
pub fn read(ic: &Ic<f64>, reading: Reading) -> Ic<f64> {
    let lower = || {
        let c = canon::canonicalise(ic).ic;
        shape(c.r, c.m)[2] < f64::default()
    };
    if reading == Reading::MirrorIdentified && lower() {
        Ic {
            m: ic.m,
            r: ic.r.map(|r| [r[0], -r[1]]),
            p: ic.p.map(|p| [p[0], -p[1]]),
        }
    } else {
        *ic
    }
}

/// The route an answer came by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    /// The encode, read on the shown axes.
    Encode,
    /// The nearest point, by the lock's solver.
    Nearest,
}

/// Whether the state was placed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// A point shows the state, on the image or at its projection.
    Placed,
    /// The state leaves the chart: a clamped control a shown axis reads, or a solve that did not converge.
    Left,
    /// Converged, but the minimiser is not isolated (`JᵀJ` below the conditioning floor).
    IllConditioned,
}

/// The settings of a call, the caller's: no tolerance is `place`'s own.
#[derive(Clone, Copy, Debug)]
pub struct Settings {
    /// The solver's settings (its residual tolerance is the lock's solve target).
    pub solve: Spec<f64>,
    /// The lock's tolerance in the block metric: on the image the residual is held to it, and a converged point within it
    /// of the least residual belongs to the fold set.
    pub tolerance: f64,
    /// Two converged points nearer than this in chart coordinates are one point.
    pub distinct: f64,
    /// How the state is read.
    pub reading: Reading,
    /// The tunable link parameters the encode route reads.
    pub params: LinkParams<f64>,
    /// A curve chart's projection tolerance (the encode route's).
    pub curve_tolerance: f64,
}

/// An answer: the point, its sheet, its residual, the route and the status; and, where the chart folds, every point
/// within tolerance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement<const K: usize> {
    /// The chart point: the nearest, or the encode's.
    pub point: [f64; 2],
    /// The sheet of the state on a chart with a second sheet; the first elsewhere.
    pub sheet: Sheet,
    /// `‖state − decode(point)‖` in the block metric: the off-slice distance.
    pub residual: f64,
    /// The route taken.
    pub route: Route,
    /// The status.
    pub status: Status,
    /// Every distinct point within the lock's tolerance of the least residual, the nearest first; the first `count`.
    pub points: [[f64; 2]; K],
    /// How many of `points` hold a point.
    pub count: usize,
}

/// A chart that can say where a state is on it: the route is the chart's.
pub trait Place {
    /// `place(state, chart)` under the selection `S`, from `seeds` (read only by the nearest-point route).
    fn place<S, const K: usize>(
        &self,
        state: &Ic<f64>,
        seeds: &[[f64; 2]; K],
        settings: &Settings,
    ) -> Placement<K>
    where
        S: Selection,
        S::MassLink: SimplexClamp;
}

/// The one function: `chart`'s own route, from `seeds`.
pub fn place<S, P, const K: usize>(
    chart: &P,
    state: &Ic<f64>,
    seeds: &[[f64; 2]; K],
    settings: &Settings,
) -> Placement<K>
where
    S: Selection,
    S::MassLink: SimplexClamp,
    P: Place,
{
    chart.place::<S, K>(state, seeds, settings)
}

fn distance9(a: &[f64; 9], b: &[f64; 9]) -> f64 {
    let mut s = f64::default();
    for k in 0..9 {
        let d = a[k] - b[k];
        s = f64::mul_add(d, d, s);
    }
    Float::sqrt(s)
}

// ── The encode route ───────────────────────────────────────────────────────────────────────────────────────────────

/// A chart with an inverse: the encode route's, and the rule for leaving it (SM5): which latent controls a shown axis
/// reads with non-zero weight. Bit `k` of [`Leaving::shown`] is `z[k]`, the layout of `Inverted::clamped`.
pub trait Leaving: ByKind {
    /// The latent controls the chart's shown axes read with non-zero weight.
    fn shown(&self) -> u32;
}

/// The controls with a non-zero entry in `q₁` or `q₂`.
impl<P: Copy + Float> Leaving for Latent<P> {
    fn shown(&self) -> u32 {
        (0..8)
            .filter(|&k| self.q1[k] != P::zero() || self.q2[k] != P::zero())
            .fold(0, |bits, k| bits | (1 << k))
    }
}

/// The ternary plot's two axes read the mass controls.
impl<P: Copy> Leaving for MassSimplex<P>
where
    f64: From<P>,
{
    fn shown(&self) -> u32 {
        0b1100_0000
    }
}

/// The shape sphere reads `n̂` off the state, not a clamped control.
impl<P: Copy + spirv_std::num_traits::FloatConst> Leaving for ShapeSphere<P> {
    fn shown(&self) -> u32 {
        0
    }
}

/// The invariant charts read `L_z` and `E` or `K` off the state directly, with no latent control to clamp.
macro_rules! invariant_leaving {
    ($chart:ident) => {
        impl<P: Copy> Leaving for crate::chart::$chart<P> {
            fn shown(&self) -> u32 {
                0
            }
        }
    };
}

invariant_leaving!(InvariantLE);
invariant_leaving!(InvariantLK);

impl<C> Place for C
where
    C: Leaving,
    f64: From<C::Param>,
{
    fn place<S, const K: usize>(
        &self,
        state: &Ic<f64>,
        _seeds: &[[f64; 2]; K],
        settings: &Settings,
    ) -> Placement<K>
    where
        S: Selection,
        S::MassLink: SimplexClamp,
    {
        let ic = read(state, settings.reading);
        let encoded = encode_at::<S, f64>(&ic, &settings.params);
        let (coords, _) = self.coords_within::<S, f64>(&encoded, settings.curve_tolerance);
        let target = blocks(&encoded.canonical.ic);
        let sheet = Sheet::One;
        let at = |c: Coord<f64>| match c {
            Coord::At(t) if t.is_finite() => Some(t),
            Coord::Annotation => Some(f64::default()),
            _ => None,
        };
        let (Some(u), Some(v)) = (at(coords[0]), at(coords[1])) else {
            return Placement {
                point: [f64::NAN; 2],
                sheet,
                residual: f64::NAN,
                route: Route::Encode,
                status: Status::Left,
                points: [[f64::NAN; 2]; K],
                count: 0,
            };
        };
        let shown_clamped = encoded.blocks.clamped & self.shown() != 0;
        let decoded = self.decode_at_params::<S, f64>(u, v, &settings.params).ic;
        let residual = distance9(&target, &blocks(&decoded));
        let status = if shown_clamped || !residual.is_finite() {
            Status::Left
        } else {
            Status::Placed
        };
        let mut points = [[f64::NAN; 2]; K];
        if K > 0 {
            points[0] = [u, v];
        }
        Placement {
            point: [u, v],
            sheet,
            residual,
            route: Route::Encode,
            status,
            points,
            count: usize::from(K > 0),
        }
    }
}

// ── The nearest-point route ────────────────────────────────────────────────────────────────────────────────────────

/// A map the nearest-point route runs on: the chart's forward map to the block coordinates, with its slopes.
pub trait Forward: Map<f64, 9> {
    /// Whether the chart has a second sheet, which a state's own sheet then names.
    fn second_sheet(&self) -> bool {
        false
    }
}

/// A chart without an inverse, and a blend, as a chart: the nearest-point route.
pub struct Nearest<M>(pub M);

impl<M: Forward> Place for Nearest<M> {
    fn place<S, const K: usize>(
        &self,
        state: &Ic<f64>,
        seeds: &[[f64; 2]; K],
        settings: &Settings,
    ) -> Placement<K>
    where
        S: Selection,
        S::MassLink: SimplexClamp,
    {
        let ic = read(state, settings.reading);
        let sheet = if self.0.second_sheet() {
            state_sheet(ic.m, &ic.r, &ic.p)
        } else {
            Sheet::One
        };
        nearest(
            &self.0,
            &blocks(&canon::canonicalise(&ic).ic),
            sheet,
            seeds,
            settings,
        )
    }
}

/// The nearest point to the block vector `target` over `map`, from each seed in turn.
pub fn nearest<M, const K: usize>(
    map: &M,
    target: &[f64; 9],
    sheet: Sheet,
    seeds: &[[f64; 2]; K],
    settings: &Settings,
) -> Placement<K>
where
    M: Map<f64, 9>,
{
    let t = Target {
        value: *target,
        weight: [1.0; 9],
    };
    let mut points = [[f64::NAN; 2]; K];
    let mut residuals = [f64::INFINITY; K];
    let mut count = 0;
    let mut best: Option<(lock_solve::Report<f64>, usize)> = None;
    let mut first = None;
    for (k, &seed) in seeds.iter().enumerate() {
        let report = lock_solve::solve(map, &t, seed, &settings.solve);
        first.get_or_insert(report);
        if matches!(
            report.status,
            Solve::Converged(_) | Solve::Failed(Failure::IllConditioned)
        ) {
            let nearer = best
                .as_ref()
                .is_none_or(|(b, _)| report.residual < b.residual);
            let new = points[..count]
                .iter()
                .all(|p| lock_solve::distance(*p, report.x) > settings.distinct);
            if new {
                points[count] = report.x;
                residuals[count] = report.residual;
                count += 1;
            }
            if nearer {
                best = Some((report, k));
            }
        }
    }
    let Some((report, _)) = best else {
        let report = first.unwrap_or_else(|| unreachable!("a call has at least one seed"));
        return Placement {
            point: report.x,
            sheet,
            residual: report.residual,
            route: Route::Nearest,
            status: Status::Left,
            points: [[f64::NAN; 2]; K],
            count: 0,
        };
    };
    // Keep the fold set: the points within the lock's tolerance of the least residual, the nearest first.
    let mut kept = [[f64::NAN; 2]; K];
    let mut n = 0;
    kept[n] = report.x;
    n += 1;
    for i in 0..count {
        if lock_solve::distance(points[i], report.x) > settings.distinct
            && residuals[i] <= report.residual + settings.tolerance
        {
            kept[n] = points[i];
            n += 1;
        }
    }
    let status = match report.status {
        Solve::Converged(Criterion::OnImage | Criterion::Stationary) => Status::Placed,
        Solve::Failed(Failure::IllConditioned) => Status::IllConditioned,
        Solve::Failed(_) => Status::Left,
    };
    Placement {
        point: report.x,
        sheet,
        residual: report.residual,
        route: Route::Nearest,
        status,
        points: kept,
        count: n,
    }
}

// ── A kernel chart as a forward map ────────────────────────────────────────────────────────────────────────────────

/// A kernel chart's forward map into the block coordinates, with exact slopes: `D ∘ Φ` run at [`crate::dual::Dual`]
/// ([`crate::slope`]), never by differences.
pub struct ChartMap<'a, S, C> {
    chart: &'a C,
    second_sheet: bool,
    selection: core::marker::PhantomData<S>,
}

impl<'a, S, C> ChartMap<'a, S, C> {
    /// The map of `chart` under the selection `S`.
    pub fn new(chart: &'a C) -> Self {
        ChartMap {
            chart,
            second_sheet: false,
            selection: core::marker::PhantomData,
        }
    }

    /// This map on a chart that has a second sheet.
    pub fn with_second_sheet(mut self) -> Self {
        self.second_sheet = true;
        self
    }
}

impl<S, C> Map<f64, 9> for ChartMap<'_, S, C>
where
    S: Selection,
    C: crate::chart::Chart,
    f64: From<C::Param>,
    crate::dual::Dual: From<C::Param>,
{
    fn value(&self, x: [f64; 2]) -> Option<[f64; 9]> {
        // Don't decode outside the chart's own domain: a chart there projects the point onto its feasible set, so the
        // map goes flat and the solve stalls on the boundary instead of turning back from it.
        if !matches!(self.chart.validate(x[0], x[1]), ValidationResult::Valid) {
            return None;
        }
        let ic = self.chart.decode::<S, f64>(x[0], x[1]).ic;
        let b = blocks(&ic);
        b.iter().all(|c| c.is_finite()).then_some(b)
    }

    fn jacobian(&self, x: [f64; 2]) -> Option<[[f64; 9]; 2]> {
        use crate::dual::Dual;
        if !matches!(self.chart.validate(x[0], x[1]), ValidationResult::Valid) {
            return None;
        }
        let column = |u: Dual, v: Dual| {
            let ic = self.chart.decode::<S, Dual>(u, v).ic;
            blocks(&ic).map(|c| c.d)
        };
        let j = [
            column(Dual::variable(x[0]), Dual::constant(x[1])),
            column(Dual::constant(x[0]), Dual::variable(x[1])),
        ];
        j.iter().flatten().all(|c| c.is_finite()).then_some(j)
    }
}

impl<S, C> Forward for ChartMap<'_, S, C>
where
    S: Selection,
    C: crate::chart::Chart,
    f64: From<C::Param>,
    crate::dual::Dual: From<C::Param>,
{
    fn second_sheet(&self) -> bool {
        self.second_sheet
    }
}
