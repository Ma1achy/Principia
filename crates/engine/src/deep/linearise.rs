//! A quad's linearisation: the decode at its centre, its exact slopes there, and the area factor they give.
//!
//! The linearised map is the whole composite, chart point to `(m, r, p)`: `Φ`, the decode, the canonical frame. `x₀` is
//! the field's own decode of the centre, so it is the exact sample's value bit for bit; `J_D` is the same decode run at
//! dual numbers (`kernel::slope`). A chart with no exact slope is decoded sample by sample; a morph has a patch of its own
//! ([`super::morph`]).

use kernel::chart::{Chart, ChartOut, Float, Latent, ValidationResult};
use kernel::decode::degenerate::Degenerate;
use kernel::decode::hold::apply_shared;
use kernel::decode::{Decoded, Ic};
use kernel::dual::Dual;
use kernel::generated::links::{Defaults, LinkParams, LinkReal, Selection};
use kernel::payload::PayloadReal;
use kernel::slope::{
    declaration, exact, exact_params, flag, Components, Declaration, Hit, Kink, Tier,
};
use kernel::stage::decode::DecodeOut;

use crate::contract::sim_config::{Links, SimConfig, Window};
use crate::field::chart::{Curve, Curved, Decode, Held};
use crate::field::links::{select, WithLinks};
use crate::field::FieldError;
use crate::path::blend::Blank;
use crate::path::PathError;
use crate::quadtree::repeat::Repeats;

/// A quad's linearisation about its centre.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Linearised {
    /// `x₀`: the field's decode at the centre, with the descriptor every patched sample carries.
    pub centre: DecodeOut<f64>,
    /// `J_D`: `[∂/∂u, ∂/∂v]`, each the 15 components of `(m, r, p)`.
    pub slopes: [Components; 2],
    /// The quad's half-width along `u` and `v`.
    pub half: [f64; 2],
    /// `|det J_D|`, the Gram area factor `√det(JᵀJ)`: `J_D` is 15 × 2, so it has no determinant of its own.
    pub area: f64,
}

/// Why a quad has no linearisation; each of its samples is then decoded exactly.
#[derive(Clone, Debug, PartialEq)]
pub enum Refusal {
    /// The key's chart does not decode at the centre or a corner: the exact decode gives the same error.
    Decode(FieldError),
    /// The chart declares no exact slope.
    NoSlope,
    /// The key adds a step whose slopes or kinks are not taken here: a tilt, a linear axis mapping, other links on a
    /// curved chart, or a held `L_z` under other links.
    Keyed,
    /// The quad's footprint meets a kink.
    Kink(Hit),
    /// The centre or a corner is no system.
    Degenerate(Degenerate),
    /// A component of `x₀` or `J_D` is not finite.
    NotFinite,
    /// The morph does not decode at a point of the quad.
    Path(PathError),
    /// The morph has no system at a point of the quad.
    Blank(Blank),
    /// The morph's flags change inside the quad.
    Flags,
    /// The quad holds the morph's pin.
    Pin,
    /// The morph's patch misses its exact decode by this much of the distance between neighbouring samples.
    Bent(f64),
}

/// The 15 components of `(m, r, p)`: the masses, the positions, the momenta.
pub fn components(ic: &Ic<f64>) -> Components {
    let ([m0, m1, m2], [r0, r1, r2], [p0, p1, p2]) = (ic.m, ic.r, ic.p);
    [
        m0, m1, m2, r0[0], r0[1], r1[0], r1[1], r2[0], r2[1], p0[0], p0[1], p1[0], p1[1], p2[0],
        p2[1],
    ]
}

/// `(m, r, p)` from its 15 components, [`components`]' inverse.
pub fn from_components(c: &Components) -> Ic<f64> {
    let [m0, m1, m2, r0x, r0y, r1x, r1y, r2x, r2y, p0x, p0y, p1x, p1y, p2x, p2y] = *c;
    Ic {
        m: [m0, m1, m2],
        r: [[r0x, r0y], [r1x, r1y], [r2x, r2y]],
        p: [[p0x, p0y], [p1x, p1y], [p2x, p2y]],
    }
}

/// `√det(JᵀJ)` of the two columns.
pub fn area([a, b]: &[Components; 2]) -> f64 {
    let dot = |x: &Components, y: &Components| x.iter().zip(y).map(|(x, y)| x * y).sum::<f64>();
    let aa = dot(a, a);
    if aa == 0.0 {
        return 0.0;
    }
    // `|a|·|b − (b·a/a·a)·a|`. Don't form `|a|²|b|² − (a·b)²`: its two terms cancel where the columns are near parallel.
    let k = dot(a, b) / aa;
    let rest: Components = core::array::from_fn(|i| b[i] - k * a[i]);
    libm::sqrt(aa) * libm::sqrt(dot(&rest, &rest))
}

/// The linearisation of the quad whose sim key is `sim`: its window is the quad's rectangle (`quadtree::Quad::sim`). That
/// there is one says nothing of how near the decode it is: [`super::switchover`] checks that.
pub fn linearise(sim: &SimConfig) -> Result<Linearised, Refusal> {
    let held = Held::of(sim).map_err(Refusal::Decode)?;
    let repeats = Repeats::of_sim(sim);
    let window = sim.chart.window;
    let decode = |uv: [f64; 2]| {
        held.decode(repeats.reduce(uv), sim)
            .map_err(Refusal::Decode)
    };
    let centre = decode(window.centre)?;
    // Before the slopes: a chart with no kink is not searched by the flag, yet its corner can still be no system.
    for out in corners(&window).map(decode) {
        if let Some(d) = out?.degenerate {
            return Err(Refusal::Degenerate(d));
        }
    }
    // The centre is reduced to the first period as the field's samples are, and a period is a shift, so the slopes there
    // are the quad's. No axis that `Repeats` holds crosses a pole, which would flip one.
    let slopes = slopes(&held, sim, repeats.reduce(window.centre))?;
    assemble(centre, slopes, window.half)
}

/// The window's four corners.
fn corners(w: &Window) -> [[f64; 2]; 4] {
    [[-1.0, -1.0], [1.0, -1.0], [-1.0, 1.0], [1.0, 1.0]]
        .map(|s: [f64; 2]| [0, 1].map(|k| w.centre[k] + s[k] * w.half[k]))
}

/// The linearisation from the centre's decode and the columns, refused where it could not place a sample.
pub fn assemble(
    centre: DecodeOut<f64>,
    slopes: [Components; 2],
    half: [f64; 2],
) -> Result<Linearised, Refusal> {
    if let Some(d) = centre.degenerate {
        return Err(Refusal::Degenerate(d));
    }
    let x0 = components(&centre.ic);
    if !x0
        .iter()
        .chain(slopes.iter().flatten())
        .all(|x| x.is_finite())
    {
        return Err(Refusal::NotFinite);
    }
    Ok(Linearised {
        centre,
        slopes,
        half,
        area: area(&slopes),
    })
}

/// The exact columns of the key's decode at `at`, or why it has none.
fn slopes(held: &Held, sim: &SimConfig, at: [f64; 2]) -> Result<[Components; 2], Refusal> {
    let half = sim.chart.window.half;
    let lz = sim.chart.lz_star.map(|lz| lz as f32);
    match held {
        Held::Latent(chart) => {
            if sim.links == Links::defaults() {
                return chart_slopes(chart, at, half, lz);
            }
            // The plan is unclear here; chose to refuse a held `L_z` under other links because the kink search decodes
            // under the default ones.
            if lz.is_some() {
                return Err(Refusal::Keyed);
            }
            admitted::<Defaults, _>(chart, declared(chart)?, at, half)?;
            let params = sim.links.link_params();
            select(&sim.links, Columns { chart, at, params })
                .map_err(|e| Refusal::Decode(FieldError::Decode(e)))
        }
        Held::ThirdBody(chart) => chart_slopes(chart, at, half, lz),
        Held::SideRatio(chart) => chart_slopes(chart, at, half, lz),
        Held::SuvakovPlane(chart) => chart_slopes(chart, at, half, lz),
        Held::InvariantLe(c) => chart_slopes(bare(c, sim)?, at, half, lz),
        Held::MassSimplex(c) => chart_slopes(bare(c, sim)?, at, half, lz),
        Held::BurrauThetaK(c) => chart_slopes(bare(c, sim)?, at, half, lz),
        Held::BurrauThetaLz(c) => chart_slopes(&bare(c, sim)?.chart, at, half, lz),
        Held::BurrauThetaDeltaM(c) => chart_slopes(bare(c, sim)?, at, half, lz),
        Held::ShapeSphere(c) => chart_slopes(bare(c, sim)?, at, half, lz),
    }
}

/// The curved chart alone, where the key decodes it with nothing added.
fn bare<'a, C: Curve>(curved: &'a Curved<C>, sim: &SimConfig) -> Result<&'a C, Refusal> {
    if curved.own(sim) {
        Ok(&curved.chart)
    } else {
        Err(Refusal::Keyed)
    }
}

/// `chart`'s slope declaration.
fn declared<C: Chart>(chart: &C) -> Result<&'static Declaration, Refusal> {
    declaration(chart.name()).ok_or(Refusal::NoSlope)
}

/// The exact columns of `chart` at `at` under the default links, or why the footprint has none; `L_z` held at `lz` where
/// the key holds it.
pub fn chart_slopes<C: Chart<Param = f32>>(
    chart: &C,
    at: [f64; 2],
    half: [f64; 2],
    lz: Option<f32>,
) -> Result<[Components; 2], Refusal> {
    let own = declared(chart)?;
    let Some(lz) = lz else {
        return columns(chart, own, at, half);
    };
    // The hold divides by the start's moment of inertia and can fail, so the footprint is searched even where the chart
    // has no kink.
    let edge = Declaration {
        kinks: &[Kink::FeasibilityBoundary],
        ..*own
    };
    columns(&Holding { chart, lz }, &edge, at, half)
}

fn columns<C: Chart<Param = f32>>(
    chart: &C,
    declared: &Declaration,
    at: [f64; 2],
    half: [f64; 2],
) -> Result<[Components; 2], Refusal> {
    admitted::<Defaults, C>(chart, declared, at, half)?;
    let (_, du, dv) = exact::<Defaults, C>(chart, at[0], at[1]);
    Ok([du, dv])
}

/// A chart with `L_z` held after its decode, as the decode stage holds it, so the slopes and the kink search take the
/// hold in.
struct Holding<'a, C> {
    chart: &'a C,
    lz: f32,
}

impl<C: Chart<Param = f32>> Chart for Holding<'_, C> {
    type Param = f32;

    fn map<F: Float + From<f32>>(&self, u: F, v: F) -> ChartOut<F> {
        self.chart.map(u, v)
    }

    fn name(&self) -> &str {
        self.chart.name()
    }

    fn validate(&self, u: f64, v: f64) -> ValidationResult {
        self.chart.validate(u, v)
    }

    fn decode<S, R>(&self, u: R, v: R) -> Decoded<R>
    where
        S: Selection,
        R: LinkReal + PayloadReal + From<f32>,
    {
        apply_shared(
            self.chart.decode::<S, R>(u, v),
            None,
            self.chart.forbids_energy_normalisation(),
            Some(self.lz.into()),
            self.chart.lz_hold(),
        )
        .0
    }
}

/// Whether the slopes of `chart` at `at` stand for the footprint of half-widths `half`: the chart declares an exact
/// slope and the footprint meets no kink. A footprint that is not square is searched as the square that holds it.
pub fn admitted<S, C>(
    chart: &C,
    declared: &Declaration,
    at: [f64; 2],
    half: [f64; 2],
) -> Result<(), Refusal>
where
    S: Selection,
    C: Chart,
    f64: From<C::Param>,
    Dual: From<C::Param>,
{
    if declared.tier != Some(Tier::Exact) {
        return Err(Refusal::NoSlope);
    }
    match flag::<S, C>(chart, declared, at[0], at[1], half[0].max(half[1])) {
        Some(hit) => Err(Refusal::Kink(hit)),
        None => Ok(()),
    }
}

/// The latent chart's columns under the links the key names, whose decode has no kink under any of them.
struct Columns<'a> {
    chart: &'a Latent<f32>,
    at: [f64; 2],
    params: LinkParams<f64>,
}

impl WithLinks for Columns<'_> {
    type Out = [Components; 2];

    fn with<S: Selection>(self) -> Self::Out {
        let [u, v] = self.at;
        let (_, du, dv) = exact_params::<S, _>(self.chart, u, v, &self.params);
        [du, dv]
    }
}
