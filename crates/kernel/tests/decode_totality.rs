//! Decode totality and the identities on every chart (dd_decoder §2 "From totality", §5 tests 1 and 4; chart_reference
//! §0.7, §5.2), over the chart registry (`kernel::chart::REGISTRY`), at f32 and f64:
//! - `degenerate_totality_closed_set`: `DEGENERATE`'s cause set is closed, five reasons, each with dd_decoder §2's
//!   `decode_failed` detail code, none of them 0.
//! - `degenerate_totality_registry`: the charts this file visits are the registry's, and every `Chart` impl in
//!   `kernel/src/chart` is visited, the physical-quantity mixed-axis charts under the registry's `Mixed`.
//! - `degenerate_totality_every_chart`: fuzzed `(u, v)` on every chart, `η_E` off and on where the chart allows it, past
//!   `[0,1]²` where the chart's own `validate` takes the point: every pixel carries a label, the reason its emitted
//!   values call for (`M01_TINY` from the masses, the construction's from its targets, `η_E`'s from `V₀`, `E*`, `s` and
//!   `r_min_pair_0`) or none, its `(m, r, p)` finite and its descriptor never NaN.
//! - `degenerate_totality_reasons_reached`: each reason a chart can raise is raised, on the decode it names, and the
//!   one no chart raises, `NO_QUALIFYING_SEED`, by the construction's rule on computed norms.
//! - `degenerate_totality_stage_entry`: the decode stage's body, natively at f32, writes a tag word every sample, for
//!   every compute variant, under `η_E` off and on.
//! - `decode_identities_every_chart`: test 1 on every chart over random `(u, v)` and the edges: `Σmᵢ = 1`, CoM `= 0`,
//!   `Σpᵢ = 0` and `I = 1`, each within the proposed tolerances below at each precision.
//!
//! **Domain** (pitfalls §10): the decode alone, its inputs held fixed; no trajectory.

use std::collections::BTreeSet;
use std::fmt::Debug;
use std::path::Path;

use kernel::chart::burrau::{Burrau, EuclidPlane};
use kernel::chart::energy::{invariant_rule, Mapped, Mapping, Quantity};
use kernel::chart::invariant::{l_max, InvariantChart, WarpReal};
use kernel::chart::mixed::{
    Alpha, Beta, PLambdaY, PRhoX, Quantity as Coordinate, ZBeta, ZMu1, ZMu2, ZQ0, ZQ3,
};
use kernel::chart::physical::{
    AxisE, AxisK, AxisLz, AxisVirial, EnergyAxis, MixedEnergy, MixedMassRatio,
};
use kernel::chart::{
    BurrauThetaDeltaM, BurrauThetaK, BurrauThetaLz, Chart, Float, InvariantLE, InvariantLK,
    JacobiAc, Latent, MassSimplex, Mixed, ShapeMap, ShapeSphere, SideRatio, SuvakovPlane,
    ThirdBody, ValidationResult, REGISTRY,
};
use kernel::decode::degenerate::{
    Degenerate, ALL, DETAIL_DECODE_FAILED_DEGENERATE_CONFIGURATION,
    DETAIL_DECODE_FAILED_INVALID_MASS_CONSTRUCTION, DETAIL_DECODE_FAILED_NON_FINITE_DECODE_OUTPUT,
    DETAIL_DECODE_FAILED_OTHER_RESERVED,
};
use kernel::decode::energy_norm::{self, largest};
use kernel::decode::invariant::{construct_expansion, infeasible, Outcome};
use kernel::decode::{config, mass, Decoded};
use kernel::generated::constants::ChartConstants;
use kernel::generated::links::{Defaults, LinkReal, Selection};
use kernel::payload::{PayloadReal, STATE_DECODE_FAILED};
use kernel::stage::decode::{
    self as stage, entry, ic_words, read_ic, sample_with, untag, BurrauDefaults,
    BurrauThetaDeltaMDefaults, BurrauThetaKDefaults, BurrauThetaLzDefaults, DecodeUniforms,
    DecodeVariant, EuclidPlaneDefaults, InvariantLEDefaults, InvariantLKDefaults, LatentDefaults,
    LatentStickBreaking, MassSimplexDefaults, MixedMu1AlphaDefaults, ShapeSphereDefaults,
    StickBreakingLinks, UniformChart,
};
use validation::decode_f32_eps::SplitMix;
use validation::{
    negative_control, BURRAU_THETA_LZ_FRACTION, BURRAU_THETA_LZ_K, BURRAU_THETA_MAX,
    BURRAU_THETA_MIN, EUCLID_M_MAX, EUCLID_M_MIN, EUCLID_NU_MAX, EUCLID_NU_MIN, GAMMA_K, K_MAX,
    MASS_SIMPLEX_EPS_M,
};

// ── Precisions ──────────────────────────────────────────────────────────────────────────────────────────────────

/// A precision the decoder is instantiated at.
trait Q: LinkReal + PayloadReal + WarpReal + From<f32> + Into<f64> + Debug {
    const LABEL: &'static str;
    /// The machine epsilon, as f64.
    const EPS: f64;
}

impl Q for f32 {
    const LABEL: &'static str = "f32";
    const EPS: f64 = f32::EPSILON as f64;
}

impl Q for f64 {
    const LABEL: &'static str = "f64";
    const EPS: f64 = f64::EPSILON;
}

fn f<R: Q>(x: R) -> f64 {
    x.into()
}

/// The f32 `x` at `R`, exactly.
fn of<R: Q>(x: f32) -> R {
    <R as From<f32>>::from(x)
}

// ── The registry's charts ───────────────────────────────────────────────────────────────────────────────────────

/// The link set a chart decodes under: the defaults, or `stick_breaking` the mass link, whose corner reaches `M01_TINY`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Links {
    Defaults,
    StickBreaking,
}

/// What a chart's decode must carry beyond the mass block's tag: the invariant construction's tag, recomputed from the
/// chart's own targets at `(u, v)` by the exact test (chart_reference §2.2), none for a chart with no construction.
trait Totality: Chart<Param = f32> + Sized {
    fn construction<R: Q>(&self, _u: R, _v: R) -> Option<Degenerate> {
        None
    }
}

/// `INVARIANT_INFEASIBLE` where `K* < L_z²/2` at `I = 1`.
fn short<R: Q>(k: R, lz: R) -> Option<Degenerate> {
    infeasible(R::one(), k, lz).then_some(Degenerate::InvariantInfeasible)
}

impl Totality for Latent<f32> {}
impl Totality for ShapeSphere<f32> {}
impl Totality for EuclidPlane<f32> {}
impl Totality for BurrauThetaDeltaM<f32> {}
impl Totality for MassSimplex<f32> {}
impl Totality for ThirdBody<f32> {}
impl Totality for JacobiAc<f32> {}
impl Totality for SuvakovPlane<f32> {}
impl Totality for SideRatio<f32> {}
impl<H: kernel::chart::mixed::Quantity, V: kernel::chart::mixed::Quantity> Totality
    for Mixed<H, V, f32>
{
}

impl<A: Coordinate, S: Selection> Totality for MixedMassRatio<A, S, f32> {}

/// The visits hold `L_z = 0` on a `t` axis, where the exact test is `K*`'s sign, which is `scale(t)`'s on `K`, a warped
/// `E` (`K* = K(t)`) and the virial ratio (`K* = Q(t)·|U|/2`, `U < 0`); on an `L_z` axis the targets are the held `K` and
/// `scale(t)·L_max(K)`, as the chart's rule forms them (`kernel::chart::energy::Rule`).
impl<A: Coordinate, V: EnergyAxis, S: Selection> Totality for MixedEnergy<A, V, S, f32> {
    fn construction<R: Q>(&self, _u: R, v: R) -> Option<Degenerate> {
        let lz_axis = V::QUANTITY == Quantity::Lz;
        assert!(
            lz_axis || self.held == 0.0,
            "a visit holds L_z ≠ 0 on a t axis"
        );
        assert!(
            !(V::QUANTITY == Quantity::E && self.mapping == Mapping::Linear),
            "a visit's linear E reads K* = E − U"
        );
        let (x, held) = (self.scale(v), of::<R>(self.held));
        if lz_axis {
            short(held, x * l_max(held))
        } else {
            short(x, held)
        }
    }
}

/// A mapped invariant chart's targets at `(s, t)`, as its rule forms them; the visits leave a linear `E` out, whose
/// `K* = E − U` reads the pixel's potential.
fn mapped_invariant<R: Q>(
    inv: &kernel::chart::invariant::Invariant<f32>,
    mapping: [Mapping; 2],
    energy: bool,
    s: R,
    t: R,
) -> Option<Degenerate> {
    assert!(
        !(energy && mapping[1] == Mapping::Linear),
        "a visit's linear E reads K* = E − U"
    );
    let rule = invariant_rule(inv, mapping, energy, R::zero(), s, t);
    let k = rule.k_star(R::zero());
    short(k, rule.lz_at(k))
}

impl Totality for Mapped<InvariantLE<f32>, Defaults> {
    fn construction<R: Q>(&self, u: R, v: R) -> Option<Degenerate> {
        mapped_invariant(self.chart.invariant(), self.mapping, true, u, v)
    }
}

impl Totality for Mapped<InvariantLK<f32>, Defaults> {
    fn construction<R: Q>(&self, u: R, v: R) -> Option<Degenerate> {
        mapped_invariant(self.chart.invariant(), self.mapping, false, u, v)
    }
}

/// The linear `K = K_max·v` at `L_z = 0`; warped, the chart's own.
impl Totality for Mapped<Burrau<f32>, Defaults> {
    fn construction<R: Q>(&self, u: R, v: R) -> Option<Degenerate> {
        if self.mapping[1] == Mapping::Linear {
            short(of::<R>(self.chart.k_max) * v, R::zero())
        } else {
            self.chart.construction(u, v)
        }
    }
}

impl Totality for Burrau<f32> {
    fn construction<R: Q>(&self, _u: R, v: R) -> Option<Degenerate> {
        short(self.kinetic(v), R::zero())
    }
}

impl Totality for BurrauThetaK<f32> {
    fn construction<R: Q>(&self, _u: R, v: R) -> Option<Degenerate> {
        short(self.kinetic(v), R::zero())
    }
}

impl Totality for BurrauThetaLz<f32> {
    fn construction<R: Q>(&self, _u: R, v: R) -> Option<Degenerate> {
        short(self.kinetic(), self.lz(v))
    }
}

impl Totality for InvariantLE<f32> {
    fn construction<R: Q>(&self, u: R, v: R) -> Option<Degenerate> {
        let t = self.invariant().targets(u, v);
        short(t.k, t.lz)
    }
}

impl Totality for InvariantLK<f32> {
    fn construction<R: Q>(&self, u: R, v: R) -> Option<Degenerate> {
        let t = self.invariant().targets(u, v);
        short(t.k, t.lz)
    }
}

/// A check run on each chart of the registry.
trait Visit {
    fn chart<C: Totality>(&mut self, chart: &C, links: Links);
}

/// A latent chart from `rng`: `z₀` on `[−1, 1]`, `q₁` and `q₂` on `[−spread, spread]`, the momentum block zero where
/// `rest` holds, so every pixel is a rest start.
fn latent(rng: &mut SplitMix, spread: f32, rest: bool) -> Latent<f32> {
    let mut draw = |lo: f32, hi: f32| -> [f32; 8] { core::array::from_fn(|_| rng.uniform(lo, hi)) };
    let (mut z0, mut q1, mut q2) = (
        draw(-1.0, 1.0),
        draw(-spread, spread),
        draw(-spread, spread),
    );
    if rest {
        for k in 2..6 {
            (z0[k], q1[k], q2[k]) = (0.0, 0.0, 0.0);
        }
    }
    Latent { z0, q1, q2 }
}

/// The shape sphere under `map`, its held blocks from `rng`.
fn sphere(rng: &mut SplitMix, map: ShapeMap) -> ShapeSphere<f32> {
    ShapeSphere {
        map,
        n0: [0.0, 0.0, 1.0],
        e1: [1.0, 0.0, 0.0],
        e2: [0.0, 1.0, 0.0],
        scale: 1.2,
        inertia: 1.0,
        phase: 0.0,
        z_mass: [rng.uniform(-1.0, 1.0), rng.uniform(-1.0, 1.0)],
        z_mom: core::array::from_fn(|_| rng.uniform(-1.0, 1.0)),
    }
}

/// An invariant chart's frozen part from `rng`, under the register's warp.
fn invariant(rng: &mut SplitMix) -> kernel::chart::invariant::Invariant<f32> {
    kernel::chart::invariant::Invariant {
        z_cfg: [rng.uniform(-2.0, 2.0), rng.uniform(-2.0, 2.0)],
        z_mass: [rng.uniform(-2.0, 2.0), rng.uniform(-2.0, 2.0)],
        k_max: K_MAX.number() as f32,
        gamma_k: GAMMA_K.number() as f32,
    }
}

/// The eight controls from `rng`, each on `[−2, 2]`.
fn controls(rng: &mut SplitMix) -> [f32; 8] {
    core::array::from_fn(|_| rng.uniform(-2.0, 2.0))
}

fn theta_range() -> [f32; 2] {
    [
        BURRAU_THETA_MIN.number() as f32,
        BURRAU_THETA_MAX.number() as f32,
    ]
}

/// Every chart of the registry, `v`'s check on each: several latent planes (interior, saturated, at rest, and under
/// `stick_breaking`), the shape sphere under both maps, the Burrau family, the invariant charts, the ternary plot and
/// five mixed-axis charts.
fn every_chart(v: &mut impl Visit) {
    let mut rng = SplitMix::new(24);
    for _ in 0..4 {
        v.chart(&latent(&mut rng, 0.5, false), Links::Defaults);
    }
    v.chart(&latent(&mut rng, 20.0, false), Links::Defaults);
    v.chart(&latent(&mut rng, 0.5, true), Links::Defaults);
    v.chart(&latent(&mut rng, 20.0, false), Links::StickBreaking);
    v.chart(&sphere(&mut rng, ShapeMap::Spherical), Links::Defaults);
    v.chart(&sphere(&mut rng, ShapeMap::Exponential), Links::Defaults);
    v.chart(
        &Burrau {
            nu_range: [0.05, 0.95],
            k_max: K_MAX.number() as f32,
            gamma_k: GAMMA_K.number() as f32,
        },
        Links::Defaults,
    );
    v.chart(
        &EuclidPlane {
            m_range: [EUCLID_M_MIN.number() as f32, EUCLID_M_MAX.number() as f32],
            nu_range: [EUCLID_NU_MIN.number() as f32, EUCLID_NU_MAX.number() as f32],
        },
        Links::Defaults,
    );
    v.chart(
        &BurrauThetaK {
            theta_range: theta_range(),
            k_max: K_MAX.number() as f32,
            gamma_k: GAMMA_K.number() as f32,
        },
        Links::Defaults,
    );
    v.chart(
        &BurrauThetaLz {
            theta_range: theta_range(),
            k: BURRAU_THETA_LZ_K.number() as f32,
            lz_fraction: BURRAU_THETA_LZ_FRACTION.number() as f32,
        },
        Links::Defaults,
    );
    v.chart(
        &BurrauThetaDeltaM {
            theta_range: theta_range(),
            // A target whose sum is 1 exactly at f32 and f64, so the f64 decode reads a target on its simplex: the
            // default, equal masses, rounds at f32 to a sum `2⁻²⁵` short of 1, which the decode keeps.
            m_target: [0.25, 0.375, 0.375],
        },
        Links::Defaults,
    );
    for _ in 0..2 {
        v.chart(&InvariantLE(invariant(&mut rng)), Links::Defaults);
        v.chart(&InvariantLK(invariant(&mut rng)), Links::Defaults);
    }
    v.chart(
        &MassSimplex {
            nu0: 0.5,
            eps_m: MASS_SIMPLEX_EPS_M.number() as f32,
        },
        Links::Defaults,
    );
    v.chart(
        &ThirdBody {
            m: [0.25, 0.375, 0.375],
            q: [0.3, -0.2, 0.1, 0.4],
            centre: [0.0, 0.0],
            half: [1.5, 1.5],
        },
        Links::Defaults,
    );
    let wide = [-2.0, 2.0];
    v.chart(
        &Mixed::<ZMu1, Alpha, f32>::new(controls(&mut rng), wide, [0.1, 1.4]),
        Links::Defaults,
    );
    v.chart(
        &Mixed::<Alpha, PRhoX, f32>::new(controls(&mut rng), [0.1, 1.4], [-1.5, 1.5]),
        Links::Defaults,
    );
    v.chart(
        &Mixed::<ZQ0, ZQ3, f32>::new(controls(&mut rng), wide, wide),
        Links::Defaults,
    );
    v.chart(
        &Mixed::<Beta, PLambdaY, f32>::new(controls(&mut rng), [0.2, 3.0], [-1.5, 1.5]),
        Links::Defaults,
    );
    v.chart(
        &Mixed::<ZMu2, ZBeta, f32>::new(controls(&mut rng), wide, wide),
        Links::Defaults,
    );
    v.chart(
        &JacobiAc {
            l: 0.9,
            centre: [0.2, -2.0],
            half: [0.09, 0.9],
        },
        Links::Defaults,
    );
    v.chart(
        &SuvakovPlane {
            m3: 1.0,
            centre: [0.5, 0.5],
            half: [0.5, 0.5],
        },
        Links::Defaults,
    );
    v.chart(
        &SideRatio {
            m: [0.25, 0.375, 0.375],
            centre: [1.0, 1.0],
            half: [1.0, 1.0],
        },
        Links::Defaults,
    );
    physical(v, &mut rng);
    mapped(v, &mut rng);
}

/// The energy charts under a linear mapping (`kernel::chart::energy::Mapped`), each its own chart's name.
fn mapped(v: &mut impl Visit, rng: &mut SplitMix) {
    v.chart(
        &Mapped::<_, Defaults>::new(
            InvariantLK(invariant(rng)),
            [Mapping::Linear, Mapping::Linear],
        ),
        Links::Defaults,
    );
    v.chart(
        &Mapped::<_, Defaults>::new(
            InvariantLE(invariant(rng)),
            [Mapping::Linear, Mapping::Warped],
        ),
        Links::Defaults,
    );
    v.chart(
        &Mapped::<_, Defaults>::new(
            Burrau {
                nu_range: [0.05, 0.95],
                k_max: K_MAX.number() as f32,
                gamma_k: GAMMA_K.number() as f32,
            },
            [Mapping::Warped, Mapping::Linear],
        ),
        Links::Defaults,
    );
}

/// The mixed-axis charts with a physical-quantity axis (`kernel::chart::physical`), registered as `Mixed`:
/// each energy-type axis and the virial ratio warped, `K` linear, and the mass ratio warped and linear.
fn physical(v: &mut impl Visit, rng: &mut SplitMix) {
    let (k_max, gamma_k) = (K_MAX.number() as f32, GAMMA_K.number() as f32);
    let wide = [-2.0, 2.0];
    v.chart(
        &MixedEnergy::<ZMu1, AxisK, Defaults, f32>::new(
            controls(rng),
            wide,
            k_max,
            gamma_k,
            0.0,
            Mapping::Warped,
        ),
        Links::Defaults,
    );
    v.chart(
        &MixedEnergy::<Alpha, AxisK, Defaults, f32>::new(
            controls(rng),
            [0.1, 1.4],
            k_max,
            gamma_k,
            0.0,
            Mapping::Linear,
        ),
        Links::Defaults,
    );
    v.chart(
        &MixedEnergy::<ZMu1, AxisE, Defaults, f32>::new(
            controls(rng),
            wide,
            k_max,
            gamma_k,
            0.0,
            Mapping::Warped,
        ),
        Links::Defaults,
    );
    v.chart(
        &MixedEnergy::<Alpha, AxisLz, Defaults, f32>::new(
            controls(rng),
            [0.1, 1.4],
            k_max,
            gamma_k,
            k_max,
            Mapping::Warped,
        ),
        Links::Defaults,
    );
    v.chart(
        &MixedEnergy::<ZMu1, AxisVirial, Defaults, f32>::new(
            controls(rng),
            wide,
            2.0,
            gamma_k,
            0.0,
            Mapping::Warped,
        ),
        Links::Defaults,
    );
    for mapping in [Mapping::Warped, Mapping::Linear] {
        let frozen = controls(rng).map(f64::from);
        let chart = MixedMassRatio::<ZBeta, Defaults, f64>::new(
            frozen,
            wide.map(f64::from),
            [0.05, 20.0],
            [0, 1],
            mapping,
            &kernel::generated::links::LinkParams::DEFAULT,
        )
        .expect("a realised range");
        v.chart(&chart.with_params(|x| x as f32), Links::Defaults);
    }
}

/// `n` fuzzed `(u, v)` on `[lo, hi]²`, then the corners and the edge midpoints of `[0,1]²`.
fn points(rng: &mut SplitMix, n: usize, lo: f32, hi: f32) -> Vec<[f32; 2]> {
    let mut out: Vec<[f32; 2]> = (0..n)
        .map(|_| [rng.uniform(lo, hi), rng.uniform(lo, hi)])
        .collect();
    for u in [0.0, 0.5, 1.0] {
        for v in [0.0, 0.5, 1.0] {
            out.push([u, v]);
        }
    }
    out
}

/// `D ∘ Φ` at `(u, v)` toward `e_star` under `links`, through the shared entry (`energy_norm::decode_chart`).
fn decode<C: Totality, R: Q>(chart: &C, links: Links, u: R, v: R, e_star: Option<R>) -> Decoded<R> {
    fn under<S: Selection, C: Totality, R: Q>(c: &C, u: R, v: R, e: Option<R>) -> Decoded<R> {
        energy_norm::decode_chart::<S, R, C>(c, u, v, e).0
    }
    match links {
        Links::Defaults => under::<Defaults, C, R>(chart, u, v, e_star),
        Links::StickBreaking => under::<StickBreakingLinks, C, R>(chart, u, v, e_star),
    }
}

// ── degenerate_totality_closed_set ──────────────────────────────────────────────────────────────────────────────

/// The reason's place in the type. The match has no wildcard, so a reason added to `Degenerate` fails this file's
/// build until it is listed here, and [`check_closed`] then asks for it in `ALL`.
fn index(d: Degenerate) -> usize {
    match d {
        Degenerate::M01Tiny => 0,
        Degenerate::EnergyInfeasible => 1,
        Degenerate::EnergyUnscalable => 2,
        Degenerate::InvariantInfeasible => 3,
        Degenerate::NoQualifyingSeed => 4,
    }
}

/// dd_decoder §2's map of each reason onto `decode_failed`'s detail codes, and its name.
const MAP: [(Degenerate, u32, &str); 5] = [
    (
        Degenerate::M01Tiny,
        DETAIL_DECODE_FAILED_INVALID_MASS_CONSTRUCTION,
        "M01_TINY",
    ),
    (
        Degenerate::EnergyInfeasible,
        DETAIL_DECODE_FAILED_OTHER_RESERVED,
        "ENERGY_INFEASIBLE",
    ),
    (
        Degenerate::EnergyUnscalable,
        DETAIL_DECODE_FAILED_OTHER_RESERVED,
        "ENERGY_UNSCALABLE",
    ),
    (
        Degenerate::InvariantInfeasible,
        DETAIL_DECODE_FAILED_OTHER_RESERVED,
        "INVARIANT_INFEASIBLE",
    ),
    (
        Degenerate::NoQualifyingSeed,
        DETAIL_DECODE_FAILED_DEGENERATE_CONFIGURATION,
        "NO_QUALIFYING_SEED",
    ),
];

/// `ALL` is every reason once, in the type's order; each reason's label is `decode_failed` with dd_decoder §2's code,
/// within payload §2's four, never 0 (the non-finite output, which no reason writes); and each tag word round-trips.
fn check_closed(detail: fn(Degenerate) -> u32) {
    let places: Vec<usize> = ALL.iter().map(|&d| index(d)).collect();
    assert_eq!(
        places,
        (0..5).collect::<Vec<_>>(),
        "ALL is not the closed set in order"
    );
    for (d, code, name) in MAP {
        assert_eq!(detail(d), code, "{name}'s decode_failed detail");
        assert_eq!(
            d.label(),
            (STATE_DECODE_FAILED, d.detail()),
            "{name}'s label"
        );
        assert_eq!(d.name(), name, "the reason's name");
        assert!(
            code <= DETAIL_DECODE_FAILED_OTHER_RESERVED
                && code != DETAIL_DECODE_FAILED_NON_FINITE_DECODE_OUTPUT,
            "{name}'s code {code}"
        );
        assert_eq!(untag(stage::tag(Some(d))), Ok(Some(d)), "{name}'s tag word");
    }
}

#[test]
fn degenerate_totality_closed_set() {
    check_closed(Degenerate::detail);
}

negative_control!(
    degenerate_totality_closed_set,
    "a map that records M01_TINY as a degenerate configuration must fail",
    expected = "M01_TINY's decode_failed detail",
    check_closed(|d| match d {
        Degenerate::M01Tiny => DETAIL_DECODE_FAILED_DEGENERATE_CONFIGURATION,
        other => other.detail(),
    })
);

// ── degenerate_totality_registry ────────────────────────────────────────────────────────────────────────────────

/// Collects the names of the charts visited, and their types' names.
struct Names {
    names: BTreeSet<String>,
    types: BTreeSet<String>,
}

impl Visit for Names {
    fn chart<C: Totality>(&mut self, chart: &C, _links: Links) {
        self.names.insert(chart.name().to_owned());
        let path = std::any::type_name::<C>();
        let bare = path.split('<').next().unwrap_or(path);
        self.types
            .insert(bare.rsplit("::").next().unwrap_or(bare).to_owned());
    }
}

/// Every `impl … Chart for <Name>` in `kernel/src/chart`, a macro's included, but `RestStart`, `HeldLz` and `HeldK`, likewise a registered chart with its held hidden coordinates, its
/// name the chart's (`kernel::chart::construction`); and `Paired`, a chart seen through a pair map, its name
/// and decode the chart's at the mapped point (`kernel::chart::paired`); and `ThirdBody`, a plane outside the registry
/// (`kernel::chart::third_body`; `region_d_plane` covers its decode, `engine`'s `region_d_variant` its baked entry);
/// `SuvakovPlane`, the same plane's collinear momentum family, outside it too (`region_d_plane` covers its decode, `engine`'s `region_d_variant` its baked entry); `FixedK`, the same plane at a fixed virial coefficient, outside the registry (`engine`'s `fixed_k_chart` covers its
/// decode); `Isosceles`, Zare & Chesley's isosceles section, outside it too (`roundtrip`'s `isosceles` module covers its decode);
/// `MikkolaHietarinta`, the plane's collinear point, outside it (`region_d_plane`'s `mh_chart_*` cover its decode); and
/// `BurrauLattice`, outside it too (`chart_lowering_rows` covers its decode).
fn impls() -> BTreeSet<String> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/chart");
    let mut out = BTreeSet::new();
    for e in std::fs::read_dir(&dir).expect("kernel/src/chart") {
        let text = std::fs::read_to_string(e.expect("an entry").path()).expect("a chart source");
        for line in text.lines().filter(|l| l.trim_start().starts_with("impl")) {
            if let Some(rest) = line.split(" Chart for ").nth(1) {
                let name: String = rest.chars().take_while(|c| c.is_alphanumeric()).collect();
                if ![
                    "RestStart",
                    "HeldLz",
                    "HeldK",
                    "Paired",
                    "MassRatio",
                    "FixedK",
                    "Isosceles",
                    "MikkolaHietarinta",
                    "BurrauLattice",
                ]
                .contains(&name.as_str())
                {
                    out.insert(name);
                }
            }
        }
    }
    out
}

/// Every `Chart` impl is visited, and the names the visits carry are the registry: a type whose chart is registered
/// under another's name, as the physical-quantity mixed-axis charts are `Mixed`, is visited all the same.
fn check_registry(names: Names) {
    let registry: BTreeSet<String> = REGISTRY.iter().map(|s| s.to_string()).collect();
    assert_eq!(
        registry.len(),
        REGISTRY.len(),
        "a chart is registered twice"
    );
    assert_eq!(impls(), names.types, "a Chart impl is not visited");
    assert_eq!(
        names.names, registry,
        "the charts visited are not the registry"
    );
}

fn visited() -> Names {
    let mut names = Names {
        names: BTreeSet::new(),
        types: BTreeSet::new(),
    };
    every_chart(&mut names);
    names
}

#[test]
fn degenerate_totality_registry() {
    check_registry(visited());
}

negative_control!(
    degenerate_totality_registry,
    "a visit that skips the shape sphere must fail",
    expected = "the charts visited are not the registry",
    {
        let mut names = visited();
        names.names.remove("ShapeSphere");
        check_registry(names);
    }
);

// ── degenerate_totality_every_chart ─────────────────────────────────────────────────────────────────────────────

/// The reasons the fuzz met, and the count of decodes.
struct Labels {
    /// The tag as the check reads it: the decode's own, or one a control rewrites.
    retag: fn(Option<Degenerate>) -> Option<Degenerate>,
    /// A control's defect: a NaN in the momenta of each decode `η_E` scaled.
    nan_scaled: bool,
    seen: BTreeSet<usize>,
    decodes: usize,
}

/// The tag `η_E` must raise (dd_decoder §3.7), from the emitted `V₀`, `E*`, `r_min_pair_0` and `s` of the momenta before
/// the rescale, each a comparison with no arithmetic at the decision.
fn energy_tag<R: Q>(v0: R, r_min: R, s: R, e_star: R) -> Option<Degenerate> {
    let zero = R::zero();
    if r_min == zero {
        Some(Degenerate::EnergyUnscalable)
    } else if e_star < v0 {
        Some(Degenerate::EnergyInfeasible)
    } else if s == zero && e_star != v0 {
        Some(Degenerate::EnergyUnscalable)
    } else {
        None
    }
}

/// The decode's `(m, r, p)` is finite and its descriptor never NaN, `±∞` only at the descriptor's poles
/// (`rho_ratio`'s `+∞`, `V_0`'s `−∞`).
fn check_finite<R: Q>(d: &Decoded<R>, at: &str) {
    let ic = &d.ic;
    assert!(
        ic.m.iter()
            .chain(ic.r.iter().flatten())
            .chain(ic.p.iter().flatten())
            .all(|&x| f(x).is_finite()),
        "a non-finite (m, r, p) at {at}: {ic:?}"
    );
    let x = &d.descriptor;
    let fields = [
        x.m0,
        x.m1,
        x.m2,
        x.q_mass,
        x.rho_mag,
        x.lambda_mag,
        x.rho_angle,
        x.K_0,
        x.virial_ratio,
        x.r_min_pair_0,
    ];
    assert!(
        fields.iter().all(|&v| f(v).is_finite()),
        "a non-finite descriptor field at {at}: {x:?}"
    );
    assert!(
        f(x.rho_ratio).is_finite() || f(x.rho_ratio) == f64::INFINITY,
        "rho_ratio = {:?} at {at}",
        x.rho_ratio
    );
    assert!(
        f(x.V_0).is_finite() || f(x.V_0) == f64::NEG_INFINITY,
        "V_0 = {:?} at {at}",
        x.V_0
    );
}

impl Labels {
    /// One pixel at `(u, v)` toward `e_star`: its decode is finite and carries exactly the label its emitted values call
    /// for, the mass block's first, then the construction's, then `η_E`'s.
    fn pixel<C: Totality, R: Q>(
        &mut self,
        chart: &C,
        links: Links,
        uv: [f32; 2],
        e_star: Option<R>,
    ) {
        let (u, v) = (of::<R>(uv[0]), of::<R>(uv[1]));
        let at = format!(
            "{} {} {links:?} ({u:?}, {v:?}) E* {e_star:?}",
            chart.name(),
            R::LABEL
        );
        let off = decode::<C, R>(chart, links, u, v, None);
        let mut d = decode::<C, R>(chart, links, u, v, e_star);
        let target = e_star.filter(|_| !chart.forbids_energy_normalisation());
        d.degenerate = (self.retag)(d.degenerate);
        if self.nan_scaled && d.ic.p != off.ic.p {
            d.ic.p[0][0] = R::nan();
        }
        check_finite(&d, &at);
        let m01 = Float::mul_add(d.ic.m[1], R::one(), d.ic.m[0]);
        let tiny = (m01 < <R as ChartConstants>::EPS_M01).then_some(Degenerate::M01Tiny);
        let energy = target.and_then(|e| {
            let x = &off.descriptor;
            energy_tag(x.V_0, x.r_min_pair_0, largest(&off.ic.p), e)
        });
        let want = tiny.or(chart.construction(u, v)).or(energy);
        assert_eq!(d.degenerate, want, "the label at {at}");
        if let Some(r) = d.degenerate {
            self.seen.insert(index(r));
        }
        self.decodes += 1;
    }

    /// The point the chart's decode takes for `(u, v)`: the point itself where `validate` finds it valid, the point it
    /// projects or clamps to, none where it refuses it (a refused point is labelled by the refusal and never decoded).
    fn admitted<C: Totality>(chart: &C, uv: [f32; 2]) -> Option<[f32; 2]> {
        match chart.validate(f64::from(uv[0]), f64::from(uv[1])) {
            ValidationResult::Valid => Some(uv),
            ValidationResult::Project { u, v, .. } | ValidationResult::Clamp { u, v, .. } => {
                Some([u as f32, v as f32])
            }
            ValidationResult::Reject { .. } => None,
        }
    }
}

impl Visit for Labels {
    fn chart<C: Totality>(&mut self, chart: &C, links: Links) {
        let mut rng = SplitMix::new(chart.name().len() as u64 + self.decodes as u64);
        let mut uv = points(&mut rng, 192, 0.0, 1.0);
        uv.extend(points(&mut rng, 64, -0.5, 1.5));
        for p in uv.into_iter().filter_map(|p| Self::admitted(chart, p)) {
            for r in [None, Some(0.0f32), Some(-0.3), Some(-2.0), Some(1.5)] {
                self.pixel::<C, f32>(chart, links, p, r);
                self.pixel::<C, f64>(chart, links, p, r.map(f64::from));
            }
            // `E* = V₀` exactly: the rest start's untouched, untagged case.
            let v0 = decode::<C, f32>(chart, links, p[0], p[1], None)
                .descriptor
                .V_0;
            if v0.is_finite() {
                self.pixel::<C, f32>(chart, links, p, Some(v0));
            }
            let v0 = decode::<C, f64>(chart, links, f64::from(p[0]), f64::from(p[1]), None);
            if v0.descriptor.V_0.is_finite() {
                self.pixel::<C, f64>(chart, links, p, Some(v0.descriptor.V_0));
            }
        }
    }
}

/// The tag as the decode wrote it.
fn same(d: Option<Degenerate>) -> Option<Degenerate> {
    d
}

fn check_every_chart(nan_scaled: bool) {
    let mut t = Labels {
        retag: same,
        nan_scaled,
        seen: BTreeSet::new(),
        decodes: 0,
    };
    every_chart(&mut t);
    let reached: Vec<&str> = t.seen.iter().map(|&k| ALL[k].name()).collect();
    eprintln!(
        "degenerate_totality_every_chart: {} decodes; reasons met {reached:?}",
        t.decodes
    );
    for d in [
        Degenerate::M01Tiny,
        Degenerate::EnergyInfeasible,
        Degenerate::EnergyUnscalable,
    ] {
        assert!(
            t.seen.contains(&index(d)),
            "the fuzz never met {}",
            d.name()
        );
    }
}

#[test]
fn degenerate_totality_every_chart() {
    check_every_chart(false);
}

negative_control!(
    degenerate_totality_every_chart,
    "a decode with a NaN momentum where η_E scaled must fail",
    expected = "a non-finite (m, r, p)",
    check_every_chart(true)
);

// ── degenerate_totality_reasons_reached ─────────────────────────────────────────────────────────────────────────

/// Each reason a chart raises, raised: `INVARIANT_INFEASIBLE` on the invariant charts and the `L_z` strip at a point
/// past their feasible region, with the momenta finite, the rigid rotation; `NO_QUALIFYING_SEED` by the construction
/// at a collapsed configuration (`I = 0`), the one place the expansion finds no seed; and, under the
/// totality check, the label each must carry.
fn check_reached(retag: fn(Option<Degenerate>) -> Option<Degenerate>) {
    let mut t = Labels {
        retag,
        nan_scaled: false,
        seen: BTreeSet::new(),
        decodes: 0,
    };
    let mut rng = SplitMix::new(5);
    let le = InvariantLE(invariant(&mut rng));
    let lk = InvariantLK(invariant(&mut rng));
    let strip = BurrauThetaLz {
        theta_range: theta_range(),
        k: BURRAU_THETA_LZ_K.number() as f32,
        lz_fraction: 1.5,
    };
    for p in [[-0.25f32, 0.5], [1.25, 0.75], [1.5, 1.0]] {
        t.pixel::<_, f32>(&le, Links::Defaults, p, None);
        t.pixel::<_, f64>(&le, Links::Defaults, p, None);
        t.pixel::<_, f32>(&lk, Links::Defaults, p, None);
        t.pixel::<_, f64>(&lk, Links::Defaults, p, None);
    }
    for v in [0.0f32, 1.0] {
        t.pixel::<_, f32>(&strip, Links::Defaults, [0.5, v], None);
        t.pixel::<_, f64>(&strip, Links::Defaults, [0.5, v], None);
    }
    assert!(
        t.seen.contains(&index(Degenerate::InvariantInfeasible)),
        "INVARIANT_INFEASIBLE was never raised"
    );
    let (lz, k) = (0.5f64, 1.0f64);
    let masses = mass::decode::<Defaults, f64>([0.3, -0.2]);
    let mut collapsed = config::decode::<Defaults, f64>([0.4, -0.6], &masses);
    collapsed.r = [[0.0; 2]; 3];
    collapsed.rho = [0.0; 2];
    collapsed.lambda = [0.0; 2];
    let c = construct_expansion(&masses, &collapsed, lz, k);
    assert_eq!(
        c.outcome,
        Outcome::Degenerate,
        "the collapsed configuration's outcome"
    );
    assert_eq!(
        c.outcome.tag(),
        Some(Degenerate::NoQualifyingSeed),
        "the seed rule's tag"
    );
    assert!(
        c.p.iter().flatten().all(|x| x.is_finite()),
        "the seed rule's momenta are not finite"
    );
}

#[test]
fn degenerate_totality_reasons_reached() {
    check_reached(same);
}

negative_control!(
    degenerate_totality_reasons_reached,
    "a decode that drops the construction's tag must fail",
    expected = "the label at InvariantLE",
    check_reached(|d| d.filter(|&r| r != Degenerate::InvariantInfeasible))
);

// ── degenerate_totality_stage_entry ─────────────────────────────────────────────────────────────────────────────

/// The decode stage's body for `V`, natively at f32, over `uv` with `chart`, toward `e_star`: every sample's tag word is
/// written, a reason or none, and is [`sample_with`]'s, whose decode is the CPU's `η_E` (`energy_norm::decode_chart`) bit
/// for bit, and every `(m, r, p)` is written and finite.
fn check_entry<V: DecodeVariant>(
    chart: &V::Chart,
    uv: &[[f32; 2]],
    e_star: Option<f32>,
    blank: bool,
) {
    let uniforms = DecodeUniforms {
        chart: chart.uniform(),
        flags: [stage::flags(stage::DecodeMode::Full), 0, 0, 0].into(),
        energy: stage::energy(e_star),
    };
    let n = uv.len();
    let flat: Vec<f32> = uv.iter().flatten().copied().collect();
    let mut ic = vec![f32::NAN.to_bits(); n * ic_words()];
    let mut tags = vec![u32::MAX; n];
    let mut descriptors = vec![0; n * stage::descriptor_words()];
    for i in 0..n as u32 {
        if !(blank && i == 3) {
            entry::<V>(i, &uniforms, &flat, &mut ic, &mut tags, &mut descriptors);
        }
    }
    let chart = V::Chart::from_uniform(&uniforms.chart);
    for (i, p) in uv.iter().enumerate() {
        let want = sample_with::<V::Chart, V::Links, f32>(&chart, p[0], p[1], e_star);
        // The stage's branch-free `η_E` (`energy_norm::apply_shared`) is the CPU's (`energy_norm::apply`), bit for bit:
        // the same IC, descriptor and tag, the switch's off and on cases both.
        let cpu =
            energy_norm::decode_chart::<V::Links, f32, V::Chart>(&chart, p[0], p[1], e_star).0;
        assert_eq!(
            format!("{:?}", (want.ic, want.descriptor, want.degenerate)),
            format!("{:?}", (cpu.ic, cpu.descriptor, cpu.degenerate)),
            "{}: sample {i}'s stage decode is not the CPU's toward {e_star:?}",
            V::ENTRY
        );
        let got = untag(tags[i]);
        assert_eq!(
            got,
            Ok(want.degenerate),
            "{}: sample {i}'s tag word {:#x}",
            V::ENTRY,
            tags[i]
        );
        let out = read_ic(&ic, i);
        assert!(
            out.m
                .iter()
                .chain(out.r.iter().flatten())
                .chain(out.p.iter().flatten())
                .all(|x| x.is_finite()),
            "{}: sample {i}'s (m, r, p) is not written or not finite",
            V::ENTRY
        );
    }
}

/// [`check_entry`] on every compute variant the stage is built for, the shape sphere under both maps, `η_E` off and at
/// three targets.
fn check_entries(blank: bool) {
    let mut rng = SplitMix::new(11);
    let uv = points(&mut rng, 40, 0.0, 1.0);
    for e in [None, Some(0.0), Some(-1.0), Some(2.0)] {
        check_entry::<LatentDefaults>(&latent(&mut rng, 0.5, false), &uv, e, blank);
        check_entry::<LatentStickBreaking>(&latent(&mut rng, 20.0, false), &uv, e, blank);
        check_entry::<InvariantLEDefaults>(&InvariantLE(invariant(&mut rng)), &uv, e, blank);
        check_entry::<InvariantLKDefaults>(&InvariantLK(invariant(&mut rng)), &uv, e, blank);
        let simplex = MassSimplex {
            nu0: 0.5,
            eps_m: MASS_SIMPLEX_EPS_M.number() as f32,
        };
        check_entry::<MassSimplexDefaults>(&simplex, &uv, e, blank);
        let burrau = Burrau {
            nu_range: [0.05, 0.95],
            k_max: K_MAX.number() as f32,
            gamma_k: GAMMA_K.number() as f32,
        };
        check_entry::<BurrauDefaults>(&burrau, &uv, e, blank);
        let plane = EuclidPlane {
            m_range: [EUCLID_M_MIN.number() as f32, EUCLID_M_MAX.number() as f32],
            nu_range: [EUCLID_NU_MIN.number() as f32, EUCLID_NU_MAX.number() as f32],
        };
        check_entry::<EuclidPlaneDefaults>(&plane, &uv, e, blank);
        let mixed = Mixed::<ZMu1, Alpha, f32>::new(controls(&mut rng), [-2.0, 2.0], [0.1, 1.4]);
        check_entry::<MixedMu1AlphaDefaults>(&mixed, &uv, e, blank);
        let strip_k = BurrauThetaK {
            theta_range: theta_range(),
            k_max: K_MAX.number() as f32,
            gamma_k: GAMMA_K.number() as f32,
        };
        check_entry::<BurrauThetaKDefaults>(&strip_k, &uv, e, blank);
        let strip_lz = BurrauThetaLz {
            theta_range: theta_range(),
            k: BURRAU_THETA_LZ_K.number() as f32,
            lz_fraction: BURRAU_THETA_LZ_FRACTION.number() as f32,
        };
        check_entry::<BurrauThetaLzDefaults>(&strip_lz, &uv, e, blank);
        let strip_m = BurrauThetaDeltaM {
            theta_range: theta_range(),
            m_target: [0.25, 0.375, 0.375],
        };
        check_entry::<BurrauThetaDeltaMDefaults>(&strip_m, &uv, e, blank);
        for map in [ShapeMap::Spherical, ShapeMap::Exponential] {
            check_entry::<ShapeSphereDefaults>(&sphere(&mut rng, map), &uv, e, blank);
        }
    }
}

#[test]
fn degenerate_totality_stage_entry() {
    check_entries(false);
}

negative_control!(
    degenerate_totality_stage_entry,
    "a stage that skips a sample leaves its tag unwritten and must fail",
    expected = "sample 3's tag word 0xffffffff",
    check_entries(true)
);

// ── decode_identities_every_chart ───────────────────────────────────────────────────────────────────────────────

/// The proposed tolerances for test 1 (`kernel/tests/decode_blocks.rs`, `decode_join.rs`), in the precision's eps:
/// `Σmᵢ − 1`; the CoM relative to `Σmᵢ‖rᵢ‖`; `Σpᵢ` relative to `Σ‖pᵢ‖`; `I − 1`.
const SUM_EPS: f64 = 4.0;
const COM_EPS: f64 = 4.0;
const SUM_P_EPS: f64 = 4.0;
const INERTIA_EPS: f64 = 8.0;

/// The worst of each identity, in eps, with where.
#[derive(Default)]
struct Identities {
    worst: [(f64, String); 4],
    /// A transcription defect a control introduces: `p₀`'s `p_λ` weight read with `m₁` (chart_reference §0.3's hazard).
    crossed: bool,
}

impl Identities {
    fn note(&mut self, k: usize, err: f64, at: &str) {
        if err > self.worst[k].0 || err.is_nan() {
            self.worst[k] = (err, at.to_owned());
        }
    }

    fn one<C: Totality, R: Q>(&mut self, chart: &C, links: Links, uv: [f32; 2]) {
        let (u, v) = (of::<R>(uv[0]), of::<R>(uv[1]));
        let at = format!("{} {} ({u:?}, {v:?})", chart.name(), R::LABEL);
        let d = decode::<C, R>(chart, links, u, v, None);
        let m = d.ic.m.map(f::<R>);
        let r = d.ic.r.map(|x| x.map(f::<R>));
        let mut p = d.ic.p.map(|x| x.map(f::<R>));
        if self.crossed {
            let w = (m[1] - m[0]) / (m[0] + m[1]);
            p[0] = [p[0][0] + w * p[2][0], p[0][1] + w * p[2][1]];
        }
        let eps = R::EPS;
        self.note(0, (m[0] + m[1] + m[2] - 1.0).abs() / eps, &at);
        let com = [0, 1].map(|k| (0..3).map(|i| m[i] * r[i][k]).sum::<f64>());
        let size: f64 = (0..3).map(|i| m[i] * r[i][0].hypot(r[i][1])).sum();
        self.note(1, com[0].hypot(com[1]) / (size * eps), &at);
        let scale: f64 = p.iter().map(|x| x[0].hypot(x[1])).sum();
        for s in [0, 1].map(|k| (p[0][k] + p[1][k] + p[2][k]).abs()) {
            self.note(2, if scale == 0.0 { s } else { s / (scale * eps) }, &at);
        }
        let inertia: f64 = (0..3)
            .map(|i| m[i] * (r[i][0].powi(2) + r[i][1].powi(2)))
            .sum();
        self.note(3, (inertia - 1.0).abs() / eps, &at);
    }
}

impl Visit for Identities {
    fn chart<C: Totality>(&mut self, chart: &C, links: Links) {
        let mut rng = SplitMix::new(chart.name().len() as u64);
        for p in points(&mut rng, 256, 0.0, 1.0) {
            self.one::<C, f32>(chart, links, p);
            self.one::<C, f64>(chart, links, p);
        }
    }
}

fn check_identities(crossed: bool) {
    let mut ids = Identities {
        crossed,
        ..Identities::default()
    };
    every_chart(&mut ids);
    let names = ["Σm − 1", "CoM", "Σp", "I − 1"];
    for (k, tol) in [SUM_EPS, COM_EPS, SUM_P_EPS, INERTIA_EPS]
        .into_iter()
        .enumerate()
    {
        let (err, at) = &ids.worst[k];
        eprintln!(
            "decode_identities_every_chart: {} worst {err:.3} eps at {at}",
            names[k]
        );
        assert!(*err <= tol, "{} = {err} eps at {at}, over {tol}", names[k]);
    }
}

#[test]
fn decode_identities_every_chart() {
    check_identities(false);
}

negative_control!(
    decode_identities_every_chart,
    "the crossed-mass transcription of p₀ must fail Σp = 0",
    expected = "Σp = ",
    check_identities(true)
);

/// The decode's failure tags, written from the spec, not from the implementation:
/// - The cause set (dd_decoder §2, "The `DEGENERATE` cause set"; payload §2, "`detail` failure enum"): the
///   closed set is exactly the five reasons dd_decoder §2 names, each recorded as `decode_failed` (state 5) with the
///   table's detail code, none writing 0 (the non-finite output); each tag word the stage writes round-trips and every
///   other word is refused (`cause_set_is_the_tables`).
/// - Every pixel labelled (chart_reference §0.7, "No pixel is ever rejected"): on every chart of the registry, fuzzed
///   `(u, v)` on `[0,1]²`, at f32 and f64, `η_E` off and toward real targets (`Some(0)` among them): every pixel's
///   decode is kept, its `(m, r, p)` finite and its descriptor free of NaN; a tagged pixel's label is `decode_failed`
///   with its reason's code, and the `η_E` tags fire exactly where dd_decoder §3.7's ordered cases call for them, read
///   from the decode with `η_E` off (`every_pixel_labelled`).
/// - The identities (dd_decoder §5 test 1, "every decode"; chart_reference §5.2): `Σmᵢ = 1`, CoM `= 0`, `Σpᵢ = 0` and
///   `I = 1` on every chart, at both precisions, including the decodes `η_E` rescales, whose momenta are not the
///   momentum block's (`identities_every_decode`). Tolerances: the proposed ones,
///   as `kernel/tests/decode_blocks.rs` and `decode_join.rs` state them (4 eps for `Σm`, CoM and `Σp`; 8 eps for `I`).
/// - dd_decoder §3.7, "It must be disabled" on the invariant-momentum charts, and the switch's rule (`None` is off,
///   `Some(0)` a real target): the decode stage, `sample_with`, leaves a forbidding chart's decode untouched, bit for
///   bit, under every `Some(E*)`, and the energy uniform row carries `Some(0)` as on and `None` as off
///   (`eta_switch`).
///
/// **Domain** (pitfalls §10): the decode alone, its inputs held fixed; no trajectory.
///
/// Each test has a registered negative control.
mod failure_tags {
    use std::collections::BTreeSet;

    use kernel::chart::burrau::{Burrau, EuclidPlane};
    use kernel::chart::invariant::Invariant;
    use kernel::chart::mixed::{Alpha, PRhoX, ZMu1};
    use kernel::chart::{
        BurrauThetaDeltaM, BurrauThetaK, BurrauThetaLz, Chart, InvariantLE, InvariantLK, JacobiAc,
        Latent, MassSimplex, Mixed, ShapeMap, ShapeSphere, SideRatio, SuvakovPlane, ThirdBody,
        REGISTRY,
    };
    use kernel::decode::degenerate::{Degenerate, ALL};
    use kernel::decode::energy_norm::decode_chart;
    use kernel::decode::Decoded;
    use kernel::generated::links::{Defaults, LinkReal};
    use kernel::payload::PayloadReal;
    use kernel::stage::decode::{energy, sample, sample_with, tag, target, untag, UniformChart};
    use validation::{
        negative_control, BURRAU_THETA_LZ_FRACTION, BURRAU_THETA_LZ_K, BURRAU_THETA_MAX,
        BURRAU_THETA_MIN, EUCLID_M_MAX, EUCLID_M_MIN, EUCLID_NU_MAX, EUCLID_NU_MIN, GAMMA_K, K_MAX,
        MASS_SIMPLEX_EPS_M,
    };

    // ── A deterministic draw ────────────────────────────────────────────────────────────────────────────────────────

    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> f64 {
            // splitmix64
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^= z >> 31;
            (z >> 11) as f64 / (1u64 << 53) as f64
        }

        fn uniform(&mut self, lo: f32, hi: f32) -> f32 {
            lo + (hi - lo) * self.next() as f32
        }
    }

    // ── The cause set: the table ────────────────────────────────────────────────────────────────────────────────────

    /// payload §2's `state` for a decode failure.
    const DECODE_FAILED: u32 = 5;

    /// dd_decoder §2's cause set, transcribed from the doc's table: reason, `decode_failed` `detail`.
    const TABLE: [(&str, u32); 5] = [
        ("M01_TINY", 2),
        ("NO_QUALIFYING_SEED", 1),
        ("INVARIANT_INFEASIBLE", 3),
        ("ENERGY_INFEASIBLE", 3),
        ("ENERGY_UNSCALABLE", 3),
    ];

    fn check_cause_set(table: &[(&str, u32)]) {
        let names: BTreeSet<&str> = ALL.iter().map(|d| d.name()).collect();
        let want: BTreeSet<&str> = table.iter().map(|(n, _)| *n).collect();
        assert_eq!(ALL.len(), table.len(), "the closed set's size");
        assert_eq!(names, want, "the closed set is not dd_decoder §2's");
        for d in ALL {
            let code = table
                .iter()
                .find(|(n, _)| *n == d.name())
                .map(|(_, c)| *c)
                .expect("a reason in the table");
            assert_eq!(d.detail(), code, "{}'s detail code", d.name());
            assert_eq!(d.label(), (DECODE_FAILED, code), "{}'s label", d.name());
            assert_ne!(
                d.detail(),
                0,
                "{} writes detail 0, the non-finite output",
                d.name()
            );
            assert!(
                d.detail() <= 3,
                "{}'s code is outside payload §2's four",
                d.name()
            );
        }
        // The stage's tag words: one for none, one per reason, all distinct, each round-trips, every other word refused.
        let mut words = vec![tag(None)];
        words.extend(ALL.iter().map(|&d| tag(Some(d))));
        let distinct: BTreeSet<u32> = words.iter().copied().collect();
        assert_eq!(
            distinct.len(),
            words.len(),
            "two outcomes share a tag word: {words:?}"
        );
        assert_eq!(untag(tag(None)), Ok(None), "the untagged word");
        for d in ALL {
            assert_eq!(untag(tag(Some(d))), Ok(Some(d)), "{}'s tag word", d.name());
        }
        for w in (0..=u32::from(u16::MAX)).chain(u32::MAX - 64..=u32::MAX) {
            if !distinct.contains(&w) {
                assert_eq!(
                    untag(w),
                    Err(w),
                    "word {w} decodes though no outcome writes it"
                );
            }
        }
    }

    #[test]
    fn cause_set_is_the_tables() {
        check_cause_set(&TABLE);
    }

    negative_control!(
        cause_set_is_the_tables,
        "a table that records NO_QUALIFYING_SEED as an invalid mass construction must fail",
        expected = "NO_QUALIFYING_SEED's detail code",
        check_cause_set(&[
            ("M01_TINY", 2),
            ("NO_QUALIFYING_SEED", 2),
            ("INVARIANT_INFEASIBLE", 3),
            ("ENERGY_INFEASIBLE", 3),
            ("ENERGY_UNSCALABLE", 3),
        ])
    );

    // ── Every chart ─────────────────────────────────────────────────────────────────────────────────────────────────

    trait P: LinkReal + PayloadReal + From<f32> + Into<f64> + core::fmt::Debug {
        const EPS: f64;
        const LABEL: &'static str;
    }
    impl P for f32 {
        const EPS: f64 = f32::EPSILON as f64;
        const LABEL: &'static str = "f32";
    }
    impl P for f64 {
        const EPS: f64 = f64::EPSILON;
        const LABEL: &'static str = "f64";
    }

    fn w<R: P>(x: R) -> f64 {
        x.into()
    }

    /// A check over one chart.
    trait Each {
        fn on<C: Chart<Param = f32>>(&mut self, chart: &C);
    }

    fn theta() -> [f32; 2] {
        [
            BURRAU_THETA_MIN.number() as f32,
            BURRAU_THETA_MAX.number() as f32,
        ]
    }

    fn frozen(rng: &mut Rng) -> Invariant<f32> {
        Invariant {
            z_cfg: [rng.uniform(-2.0, 2.0), rng.uniform(-2.0, 2.0)],
            z_mass: [rng.uniform(-2.0, 2.0), rng.uniform(-2.0, 2.0)],
            k_max: K_MAX.number() as f32,
            gamma_k: GAMMA_K.number() as f32,
        }
    }

    /// One instance (or more) of every chart the registry names, with parameters drawn from `seed`.
    fn every_chart(e: &mut impl Each, seed: u64) {
        let mut rng = Rng(seed);
        let draw =
            |rng: &mut Rng, h: f32| -> [f32; 8] { core::array::from_fn(|_| rng.uniform(-h, h)) };
        for _ in 0..3 {
            let c = Latent {
                z0: draw(&mut rng, 1.5),
                q1: draw(&mut rng, 0.7),
                q2: draw(&mut rng, 0.7),
            };
            e.on(&c);
        }
        for map in [ShapeMap::Spherical, ShapeMap::Exponential] {
            let c = ShapeSphere {
                map,
                n0: [0.0, 0.0, 1.0],
                e1: [1.0, 0.0, 0.0],
                e2: [0.0, 1.0, 0.0],
                scale: 1.0,
                inertia: 1.0,
                phase: rng.uniform(-1.0, 1.0),
                z_mass: [rng.uniform(-1.5, 1.5), rng.uniform(-1.5, 1.5)],
                z_mom: core::array::from_fn(|_| rng.uniform(-1.5, 1.5)),
            };
            e.on(&c);
        }
        e.on(&Burrau {
            nu_range: [0.1, 0.9],
            k_max: K_MAX.number() as f32,
            gamma_k: GAMMA_K.number() as f32,
        });
        e.on(&EuclidPlane {
            m_range: [EUCLID_M_MIN.number() as f32, EUCLID_M_MAX.number() as f32],
            nu_range: [EUCLID_NU_MIN.number() as f32, EUCLID_NU_MAX.number() as f32],
        });
        e.on(&BurrauThetaK {
            theta_range: theta(),
            k_max: K_MAX.number() as f32,
            gamma_k: GAMMA_K.number() as f32,
        });
        e.on(&BurrauThetaLz {
            theta_range: theta(),
            k: BURRAU_THETA_LZ_K.number() as f32,
            lz_fraction: BURRAU_THETA_LZ_FRACTION.number() as f32,
        });
        e.on(&BurrauThetaDeltaM {
            theta_range: theta(),
            m_target: [0.5, 0.25, 0.25],
        });
        e.on(&InvariantLE(frozen(&mut rng)));
        e.on(&InvariantLK(frozen(&mut rng)));
        e.on(&MassSimplex {
            nu0: 0.4,
            eps_m: MASS_SIMPLEX_EPS_M.number() as f32,
        });
        e.on(&ThirdBody {
            m: [0.25, 0.375, 0.375],
            q: [0.3, -0.2, 0.1, 0.4],
            centre: [0.0, 0.0],
            half: [1.5, 1.5],
        });
        let f = draw(&mut rng, 1.5);
        e.on(&Mixed::<ZMu1, Alpha, f32>::new(f, [-2.0, 2.0], [0.1, 1.4]));
        let f = draw(&mut rng, 1.5);
        e.on(&Mixed::<Alpha, PRhoX, f32>::new(f, [0.2, 1.3], [-1.0, 1.0]));
        e.on(&JacobiAc {
            l: rng.uniform(-0.9, 0.9),
            centre: [rng.uniform(0.15, 1.5), rng.uniform(-2.0, 2.0)],
            half: [0.1, 0.9],
        });
        e.on(&SuvakovPlane {
            m3: rng.uniform(0.5, 10.0),
            centre: [rng.uniform(0.0, 1.0), rng.uniform(0.0, 1.0)],
            half: [0.5, 0.5],
        });
        e.on(&SideRatio {
            m: [0.25, 0.375, 0.375],
            centre: [1.0, 1.0],
            half: [1.0, 1.0],
        });
    }

    /// `n` points on `[0,1]²`, then its corners and edge midpoints.
    fn points(rng: &mut Rng, n: usize) -> Vec<[f32; 2]> {
        let mut out: Vec<[f32; 2]> = (0..n)
            .map(|_| [rng.uniform(0.0, 1.0), rng.uniform(0.0, 1.0)])
            .collect();
        for u in [0.0, 0.5, 1.0] {
            for v in [0.0, 0.5, 1.0] {
                out.push([u, v]);
            }
        }
        out
    }

    /// The energy targets: off, a real zero, bound, deeply bound, unbound.
    const TARGETS: [Option<f32>; 5] = [None, Some(0.0), Some(-0.5), Some(-30.0), Some(2.0)];

    fn dec<C: Chart<Param = f32>, R: P>(c: &C, uv: [f32; 2], e: Option<f32>) -> Decoded<R> {
        let e = e.map(<R as From<f32>>::from);
        decode_chart::<Defaults, R, C>(
            c,
            <R as From<f32>>::from(uv[0]),
            <R as From<f32>>::from(uv[1]),
            e,
        )
        .0
    }

    // ── Every pixel labelled ────────────────────────────────────────────────────────────────────────────────────────

    struct Labelled {
        names: BTreeSet<String>,
        seen: BTreeSet<&'static str>,
        pixels: usize,
        /// A control's defect: a decode whose `η_E` tag is dropped.
        drop_energy: bool,
    }

    impl Labelled {
        fn pixel<C: Chart<Param = f32>, R: P>(&mut self, c: &C, uv: [f32; 2], e: Option<f32>) {
            let at = format!("{} {} {uv:?} E* {e:?}", c.name(), R::LABEL);
            let off: Decoded<R> = dec(c, uv, None);
            let mut d: Decoded<R> = dec(c, uv, e);
            if self.drop_energy
                && matches!(
                    d.degenerate,
                    Some(Degenerate::EnergyInfeasible | Degenerate::EnergyUnscalable)
                )
            {
                d.degenerate = None;
            }
            let ic = &d.ic;
            assert!(
                ic.m.iter()
                    .chain(ic.r.iter().flatten())
                    .chain(ic.p.iter().flatten())
                    .all(|&x| w(x).is_finite()),
                "pixel dropped to a non-finite (m, r, p) at {at}"
            );
            let x = &d.descriptor;
            for (name, v) in [
                ("m0", x.m0),
                ("m1", x.m1),
                ("m2", x.m2),
                ("q_mass", x.q_mass),
                ("rho_mag", x.rho_mag),
                ("lambda_mag", x.lambda_mag),
                ("rho_ratio", x.rho_ratio),
                ("rho_angle", x.rho_angle),
                ("K_0", x.K_0),
                ("V_0", x.V_0),
                ("virial_ratio", x.virial_ratio),
                ("r_min_pair_0", x.r_min_pair_0),
            ] {
                assert!(!w(v).is_nan(), "descriptor {name} is NaN at {at}");
            }
            // The η_E part of the label, dd_decoder §3.7's cases in order, read from the decode with η_E off; an earlier
            // block's tag (the decode with η_E off carries it) is kept.
            let allowed = !c.forbids_energy_normalisation();
            let want = match (off.degenerate, e.filter(|_| allowed)) {
                (Some(earlier), _) => Some(earlier),
                (None, None) => None,
                (None, Some(es)) => {
                    let es = w(<R as From<f32>>::from(es));
                    let u = w(off.descriptor.V_0);
                    let rest = off.ic.p.iter().flatten().all(|&p| w(p) == 0.0);
                    if w(off.descriptor.r_min_pair_0) == 0.0 {
                        Some(Degenerate::EnergyUnscalable)
                    } else if es < u {
                        Some(Degenerate::EnergyInfeasible)
                    } else if rest && es > u {
                        Some(Degenerate::EnergyUnscalable)
                    } else {
                        None
                    }
                }
            };
            assert_eq!(d.degenerate, want, "the label at {at}");
            if let Some(r) = d.degenerate {
                assert_eq!(
                    r.label().0,
                    DECODE_FAILED,
                    "{} is not a decode_failed label at {at}",
                    r.name()
                );
                self.seen.insert(r.name());
            }
            self.pixels += 1;
        }
    }

    impl Each for Labelled {
        fn on<C: Chart<Param = f32>>(&mut self, c: &C) {
            self.names.insert(c.name().to_owned());
            let mut rng = Rng(0xA5A5 ^ self.pixels as u64);
            for uv in points(&mut rng, 96) {
                for e in TARGETS {
                    self.pixel::<C, f32>(c, uv, e);
                    self.pixel::<C, f64>(c, uv, e);
                }
            }
        }
    }

    fn check_labelled(drop_energy: bool) {
        let mut l = Labelled {
            names: BTreeSet::new(),
            seen: BTreeSet::new(),
            pixels: 0,
            drop_energy,
        };
        every_chart(&mut l, 2024);
        let registry: BTreeSet<String> = REGISTRY.iter().map(|s| s.to_string()).collect();
        assert_eq!(
            l.names, registry,
            "the charts visited are not the registry's"
        );
        eprintln!(
            "every_pixel_labelled: {} pixels; reasons met {:?}",
            l.pixels, l.seen
        );
        for r in ["ENERGY_INFEASIBLE", "ENERGY_UNSCALABLE"] {
            assert!(l.seen.contains(r), "the fuzz never met {r}");
        }
    }

    #[test]
    fn every_pixel_labelled() {
        check_labelled(false);
    }

    negative_control!(
        every_pixel_labelled,
        "a decode that drops η_E's tag must fail",
        expected = "the label at",
        check_labelled(true)
    );

    // ── The identities on every decode ──────────────────────────────────────────────────────────────────────────────

    /// The proposed tolerances for Σm, CoM, I and Σp, in eps.
    const TOL: [f64; 4] = [4.0, 4.0, 4.0, 8.0];
    const NAMES: [&str; 4] = ["Σm − 1", "CoM", "Σp", "I − 1"];

    struct Identities {
        worst: [(f64, String); 4],
        names: BTreeSet<String>,
        /// A control's defect: body 0's momentum doubled, the momentum's transcription broken.
        broken: bool,
    }

    impl Identities {
        fn one<C: Chart<Param = f32>, R: P>(&mut self, c: &C, uv: [f32; 2], e: Option<f32>) {
            let d: Decoded<R> = dec(c, uv, e);
            let at = format!("{} {} {uv:?} E* {e:?}", c.name(), R::LABEL);
            let m = d.ic.m.map(w);
            let r = d.ic.r.map(|x| x.map(w));
            let mut p = d.ic.p.map(|x| x.map(w));
            if self.broken {
                p[0] = [2.0 * p[0][0], 2.0 * p[0][1]];
            }
            let eps = R::EPS;
            let sum_m = (m[0] + m[1] + m[2] - 1.0).abs() / eps;
            let com = [0, 1].map(|k| (0..3).map(|i| m[i] * r[i][k]).sum::<f64>());
            let size: f64 = (0..3).map(|i| m[i] * r[i][0].hypot(r[i][1])).sum();
            let com = com[0].hypot(com[1]) / (size * eps);
            let scale: f64 = p.iter().map(|x| x[0].hypot(x[1])).sum();
            let sum_p = [0, 1]
                .map(|k| (p[0][k] + p[1][k] + p[2][k]).abs())
                .into_iter()
                .fold(0.0f64, f64::max);
            let sum_p = if scale == 0.0 {
                sum_p
            } else {
                sum_p / (scale * eps)
            };
            let inertia: f64 = (0..3)
                .map(|i| m[i] * (r[i][0] * r[i][0] + r[i][1] * r[i][1]))
                .sum();
            let inertia = (inertia - 1.0).abs() / eps;
            for (k, v) in [sum_m, com, sum_p, inertia].into_iter().enumerate() {
                if v > self.worst[k].0 || v.is_nan() {
                    self.worst[k] = (v, at.clone());
                }
            }
        }
    }

    impl Each for Identities {
        fn on<C: Chart<Param = f32>>(&mut self, c: &C) {
            self.names.insert(c.name().to_owned());
            let mut rng = Rng(0x5EED ^ c.name().len() as u64);
            for uv in points(&mut rng, 128) {
                for e in TARGETS {
                    self.one::<C, f32>(c, uv, e);
                    self.one::<C, f64>(c, uv, e);
                }
            }
        }
    }

    fn check_identities(broken: bool) {
        let mut ids = Identities {
            worst: Default::default(),
            names: BTreeSet::new(),
            broken,
        };
        every_chart(&mut ids, 77);
        let registry: BTreeSet<String> = REGISTRY.iter().map(|s| s.to_string()).collect();
        assert_eq!(
            ids.names, registry,
            "the charts visited are not the registry's"
        );
        for k in 0..4 {
            let (v, at) = &ids.worst[k];
            eprintln!(
                "identities_every_decode: {} worst {v:.3} eps at {at}",
                NAMES[k]
            );
            assert!(
                *v <= TOL[k],
                "{} = {v} eps at {at}, over {}",
                NAMES[k],
                TOL[k]
            );
        }
    }

    #[test]
    fn identities_every_decode() {
        check_identities(false);
    }

    negative_control!(
        identities_every_decode,
        "a decode whose body-0 momentum is doubled must fail Σp = 0",
        expected = "Σp = ",
        check_identities(true)
    );

    // ── dd_decoder §3.7: the switch in the stage ────────────────────────────────────────────────────────────────────

    /// `chart`, through the decode stage's source at f32 and f64, under each `Some(E*)`, decodes bit for bit as with `η_E`
    /// off.
    fn ignores_target<C>(chart: &C, uv: &[[f32; 2]])
    where
        C: kernel::chart::ChartDecode + UniformChart + Chart<Param = f32>,
    {
        for &p in uv {
            let off32 = sample::<C, Defaults, f32>(chart, p[0], p[1]);
            let off64 = sample::<C, Defaults, f64>(chart, f64::from(p[0]), f64::from(p[1]));
            for e in [0.0f32, -0.5, 2.0, -30.0] {
                let on32 = sample_with::<C, Defaults, f32>(chart, p[0], p[1], Some(e));
                let on64 = sample_with::<C, Defaults, f64>(
                    chart,
                    f64::from(p[0]),
                    f64::from(p[1]),
                    Some(f64::from(e)),
                );
                assert_eq!(
                    format!("{:?}", (on32.ic, on32.descriptor, on32.degenerate)),
                    format!("{:?}", (off32.ic, off32.descriptor, off32.degenerate)),
                    "{} at {p:?}: the stage did not ignore E* = {e} (f32)",
                    chart.name()
                );
                assert_eq!(
                    format!("{:?}", (on64.ic, on64.descriptor, on64.degenerate)),
                    format!("{:?}", (off64.ic, off64.descriptor, off64.degenerate)),
                    "{} at {p:?}: the stage did not ignore E* = {e} (f64)",
                    chart.name()
                );
            }
        }
    }

    fn check_switch(latent_too: bool) {
        // The energy row: None off, Some(E*) on with E*'s bits, Some(0) on (a real target), -0 kept as given.
        assert_eq!(target(energy(None)), None, "None is not off");
        for e in [0.0f32, -0.0, -0.5, 2.0, f32::MIN_POSITIVE] {
            assert_eq!(
                target(energy(Some(e))).map(f32::to_bits),
                Some(e.to_bits()),
                "Some({e}) is not on"
            );
        }
        let mut rng = Rng(9);
        let uv = points(&mut rng, 24);
        let le = InvariantLE(frozen(&mut rng));
        let lk = InvariantLK(frozen(&mut rng));
        let b = Burrau {
            nu_range: [0.1, 0.9],
            k_max: K_MAX.number() as f32,
            gamma_k: GAMMA_K.number() as f32,
        };
        assert!(
            le.forbids_energy_normalisation()
                && lk.forbids_energy_normalisation()
                && b.forbids_energy_normalisation()
        );
        ignores_target(&le, &uv);
        ignores_target(&lk, &uv);
        ignores_target(&b, &uv);
        // Some(0) is a real target on a chart that allows η_E: a moving latent plane's momenta change.
        let mut draw = |h: f32| -> [f32; 8] { core::array::from_fn(|_| rng.uniform(-h, h)) };
        let lat = Latent {
            z0: draw(1.0),
            q1: draw(0.5),
            q2: draw(0.5),
        };
        let moved = uv.iter().any(|p| {
            let off = sample::<Latent<f32>, Defaults, f64>(&lat, f64::from(p[0]), f64::from(p[1]));
            let on = sample_with::<Latent<f32>, Defaults, f64>(
                &lat,
                f64::from(p[0]),
                f64::from(p[1]),
                Some(0.0),
            );
            off.degenerate.is_none() && on.degenerate.is_none() && on.ic.p != off.ic.p
        });
        assert!(
            moved,
            "Some(0) left every latent decode as off: it is read as off"
        );
        if latent_too {
            ignores_target(&lat, &uv);
        }
    }

    #[test]
    fn eta_switch() {
        check_switch(false);
    }

    negative_control!(
        eta_switch,
        "the latent chart, which allows η_E, must not ignore the target",
        expected = "the stage did not ignore",
        check_switch(true)
    );
}

/// No pixel of a chart is infeasible, written from the spec (chart_reference §2.1 "no pixel is infeasible
/// by construction"; chart_decoder_contract Part 5; inverse_encode_contract § "Chart-aware validation"), not from the
/// implementation. They add three angles to the implementer's grid sweep:
/// - `stage_entry_sweep`: the 257 × 257 grid on `[0,1]²`, edges and corners included, through the kernel's own
///   entry path at f32: each chart the decode stage is built for, at the task's parameter sets, read back from its f32
///   uniform (`UniformChart::from_uniform(uniform())`, as the kernel reads it) and decoded by `stage::decode::sample`,
///   the function the GPU kernel monomorphises: 0 forbidden (`validate` on the uniform-read chart), 0 non-finite
///   `(m, r, p)`, and on the warp charts 0 `INVARIANT_INFEASIBLE`.
/// - `warp_off_grid`: the warp's claim is for every point of `[0,1]²`, not only the grid's: on `(L_z, E)`,
///   `(L_z, K)`, `(ν, K)`, `Φ_θ,K` and `Φ_θ,L_z` at each warp set (`γ_K` the register's and the edge `γ_K = 1`), at f64
///   and f32, the floats next to each edge and to the centre line and seeded uniform points give 0 `INVARIANT_INFEASIBLE`,
///   0 forbidden, 0 non-finite.
/// - `mixed_closed_edges`: each derived mixed-axis quantity at its link's closed codomain edge (the task's
///   edge set: `α = π/2`, `|p| = q_max`, and every other edge), where the link inverse can make `z` non-finite: at the
///   exact edges and the floats next to them, the decoder controls `Mixed::controls`, the decoded `(m, r, p)` are
///   finite and `validate` is `Valid`, at f64 and f32.
///
/// **Thresholds**: none; every assertion is a count of 0 or a set equality. Parameter sets are the register's
/// (`validation`'s re-export of `ledger::constants`) and the values named here.
///
/// **Domain** (pitfalls §10): the stateless decode, inputs fixed; no trajectory. Bounded: fixed point counts.
///
/// Each test has a registered negative control naming the panic it expects.
mod feasible_pixels {
    use kernel::chart::burrau as nu_axis;
    use kernel::chart::burrau_acute::{decode_theta_k, decode_theta_lz};
    use kernel::chart::invariant::{self, Invariant, InvariantBlocks, WarpReal};
    use kernel::chart::mixed::{
        Alpha, Beta, PLambdaX, PLambdaY, PRhoX, PRhoY, Quantity, ZMu1, ZMu2, ZQ0,
    };
    use kernel::chart::{
        Burrau, BurrauThetaK, BurrauThetaLz, Chart, EuclidPlane, InvariantLE, InvariantLK, Latent,
        MassSimplex, Mixed, ValidationResult,
    };
    use kernel::decode::invariant::Outcome;
    use kernel::decode::{self, Decoded};
    use kernel::generated::links::{Defaults, LinkReal};
    use kernel::payload::PayloadReal;
    use kernel::stage::decode::{sample, UniformChart};
    use validation::{
        negative_control, BURRAU_THETA_LZ_FRACTION, BURRAU_THETA_LZ_K, BURRAU_THETA_MAX,
        BURRAU_THETA_MIN, EUCLID_M_MAX, EUCLID_M_MIN, EUCLID_NU_MAX, EUCLID_NU_MIN, GAMMA_K, K_MAX,
        MASS_SIMPLEX_EPS_M,
    };

    /// Grid divisions per axis: 257 points `k/256`.
    const N: u32 = 256;

    /// Seeded uniform points per chart in the off-grid test.
    const RANDOM_POINTS: usize = 2048;

    trait Q: LinkReal + PayloadReal + WarpReal + Send + Sync + 'static {
        const LABEL: &'static str;
        fn of(x: f64) -> Self;
        fn f(self) -> f64;
        fn up(self) -> Self;
        fn down(self) -> Self;
    }

    impl Q for f64 {
        const LABEL: &'static str = "f64";
        fn of(x: f64) -> Self {
            x
        }
        fn f(self) -> f64 {
            self
        }
        fn up(self) -> Self {
            self.next_up()
        }
        fn down(self) -> Self {
            self.next_down()
        }
    }

    impl Q for f32 {
        const LABEL: &'static str = "f32";
        fn of(x: f64) -> Self {
            x as f32
        }
        fn f(self) -> f64 {
            self as f64
        }
        fn up(self) -> Self {
            self.next_up()
        }
        fn down(self) -> Self {
            self.next_down()
        }
    }

    /// SplitMix64, uniform on `[0, 1)`.
    struct Rng(u64);

    impl Rng {
        fn unit(&mut self) -> f64 {
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut x = self.0;
            x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            x ^= x >> 31;
            (x >> 11) as f64 / (1u64 << 53) as f64
        }
    }

    fn state_finite<R: Q>(d: &Decoded<R>) -> bool {
        let ic = d.ic;
        ic.m.iter()
            .chain(ic.r.iter().flatten())
            .chain(ic.p.iter().flatten())
            .all(|x| x.is_finite())
    }

    /// The warp sets: `K_max`, `γ_K` the register's (proposed, not yet calibrated: the values the charts ship with), and
    /// the edge set `γ_K = 1` (chart_reference §2.1, `γ_K ≥ 1`).
    fn warp_sets() -> [(f64, f64); 2] {
        [(K_MAX.number(), GAMMA_K.number()), (K_MAX.number(), 1.0)]
    }

    /// The task's two invariant-chart slices: the configuration and mass controls at 0, and a fixed draw on `[−1, 1]⁴`.
    fn invariant_slices() -> [[f64; 4]; 2] {
        [[0.0; 4], [0.37, -0.81, 0.52, -0.14]]
    }

    // ── 1. The kernel's entry path on the grid, at f32 ─────────────────────────────────────────────────────────────────

    /// What the stage sweep found on one chart.
    #[derive(Debug, Default)]
    struct Found {
        forbidden: u32,
        nonfinite: u32,
        infeasible: u32,
    }

    /// Sweeps `chart`, read back from its own uniform, over the grid through `stage::decode::sample` at f32; `outcome`
    /// is the construction's outcome on the uniform-read chart, where it has one.
    fn stage_sweep<C: UniformChart>(
        chart: &C,
        outcome: Option<fn(&C, f32, f32) -> Outcome>,
    ) -> Found {
        let read = C::from_uniform(&chart.uniform());
        let mut found = Found::default();
        for j in 0..=N {
            for i in 0..=N {
                let (u, v) = (i as f32 / N as f32, j as f32 / N as f32);
                if read.validate(u as f64, v as f64) != ValidationResult::Valid {
                    found.forbidden += 1;
                }
                let out = sample::<C, Defaults, f32>(&read, u, v);
                let finite = out
                    .ic
                    .m
                    .iter()
                    .chain(out.ic.r.iter().flatten())
                    .chain(out.ic.p.iter().flatten())
                    .all(|x| x.is_finite());
                if !finite {
                    found.nonfinite += 1;
                }
                if let Some(o) = outcome {
                    if o(&read, u, v) == Outcome::Infeasible {
                        found.infeasible += 1;
                    }
                }
            }
        }
        found
    }

    fn assert_clean(name: &str, found: Found) {
        println!("stage sweep {name}: {found:?}");
        assert_eq!(found.forbidden, 0, "{name}: forbidden pixels");
        assert_eq!(found.nonfinite, 0, "{name}: non-finite (m, r, p)");
        assert_eq!(found.infeasible, 0, "{name}: INVARIANT_INFEASIBLE pixels");
    }

    fn le_outcome(c: &InvariantLE<f32>, u: f32, v: f32) -> Outcome {
        invariant::decode::<Defaults, f32, _>(c, u, v).1
    }

    fn lk_outcome(c: &InvariantLK<f32>, u: f32, v: f32) -> Outcome {
        invariant::decode::<Defaults, f32, _>(c, u, v).1
    }

    fn nu_k_outcome(c: &Burrau<f32>, u: f32, v: f32) -> Outcome {
        nu_axis::decode(c, u, v).1
    }

    fn stage_entry_sweep(latent_z0: [f32; 8]) {
        let e = |k: usize| -> [f32; 8] { std::array::from_fn(|i| if i == k { 1.0 } else { 0.0 }) };
        assert_clean(
            "Latent (z₀ given, q₁ = ê_0, q₂ = ê_5)",
            stage_sweep(
                &Latent {
                    z0: latent_z0,
                    q1: e(0),
                    q2: e(5),
                },
                None,
            ),
        );
        for (k_max, gamma_k) in warp_sets() {
            for h in invariant_slices() {
                let inv = Invariant {
                    z_cfg: [h[0] as f32, h[1] as f32],
                    z_mass: [h[2] as f32, h[3] as f32],
                    k_max: k_max as f32,
                    gamma_k: gamma_k as f32,
                };
                let set = format!("γ_K = {gamma_k}, slice {h:?}");
                assert_clean(
                    &format!("(L_z, E) {set}"),
                    stage_sweep(&InvariantLE(inv), Some(le_outcome)),
                );
                assert_clean(
                    &format!("(L_z, K) {set}"),
                    stage_sweep(&InvariantLK(inv), Some(lk_outcome)),
                );
            }
            let nu_k = Burrau {
                nu_range: [EUCLID_NU_MIN.number() as f32, EUCLID_NU_MAX.number() as f32],
                k_max: k_max as f32,
                gamma_k: gamma_k as f32,
            };
            assert_clean(
                &format!("(ν, K) γ_K = {gamma_k}"),
                stage_sweep(&nu_k, Some(nu_k_outcome)),
            );
        }
        assert_clean(
            "mass simplex",
            stage_sweep(
                &MassSimplex {
                    nu0: 0.5f32,
                    eps_m: MASS_SIMPLEX_EPS_M.number() as f32,
                },
                None,
            ),
        );
        assert_clean(
            "Euclid plane",
            stage_sweep(
                &EuclidPlane {
                    m_range: [EUCLID_M_MIN.number() as f32, EUCLID_M_MAX.number() as f32],
                    nu_range: [EUCLID_NU_MIN.number() as f32, EUCLID_NU_MAX.number() as f32],
                },
                None,
            ),
        );
        let [lo, hi] = Alpha::DOMAIN;
        let alpha_edge = inward::<f32>(Alpha::DOMAIN);
        for (name, v_range) in [
            (
                "inside",
                [(lo + (hi - lo) / 4.0) as f32, (hi - (hi - lo) / 4.0) as f32],
            ),
            ("closed edge", alpha_edge),
        ] {
            assert_clean(
                &format!("mixed (z_μ1, α), α range {name}"),
                stage_sweep(
                    &Mixed::<ZMu1, Alpha, f32>::new([0.0; 8], [-1.0, 1.0], v_range),
                    None,
                ),
            );
        }
    }

    #[test]
    fn stage_entry_sweep_test() {
        stage_entry_sweep([0.0; 8]);
    }

    negative_control!(
    stage_entry_sweep_test,
    "a latent chart whose z₀ holds a NaN decodes to a non-finite (m, r, p), which the stage sweep must catch",
    expected = "non-finite (m, r, p)",
    {
        let mut z0 = [0.0f32; 8];
        z0[0] = f32::NAN;
        stage_entry_sweep(z0);
    }
);

    // ── 2. The warp's claim off the grid ───────────────────────────────────────────────────────────────────────────────

    /// The off-grid points: every pair of the edge-adjacent values (0, the least positive float, `next_up(0)`'s
    /// neighbour, ½ and its neighbours, `next_down(1)`, 1) and seeded uniform points.
    fn off_grid<R: Q>(seed: u64) -> Vec<(R, R)> {
        let z = R::of(0.0);
        let h = R::of(0.5);
        let one = R::of(1.0);
        let edge = [z, z.up(), z.up().up(), h.down(), h, h.up(), one.down(), one];
        let mut pts: Vec<(R, R)> = edge
            .iter()
            .flat_map(|&u| edge.iter().map(move |&v| (u, v)))
            .collect();
        let mut rng = Rng(seed);
        for _ in 0..RANDOM_POINTS {
            pts.push((R::of(rng.unit()), R::of(rng.unit())));
        }
        pts
    }

    /// One warp chart's decode with its outcome.
    type WarpDecode<C, R> = fn(&C, R, R) -> (Decoded<R>, Outcome);

    fn check_warp<R: Q, C: Chart<Param = R>>(name: &str, chart: &C, decode: WarpDecode<C, R>) {
        let mut bad = Vec::new();
        for (u, v) in off_grid::<R>(0x0A35_0001) {
            let (d, o) = decode(chart, u, v);
            if o == Outcome::Infeasible {
                bad.push(format!("INVARIANT_INFEASIBLE at ({u:?}, {v:?})"));
            }
            if chart.validate(u.f(), v.f()) != ValidationResult::Valid {
                bad.push(format!("forbidden at ({u:?}, {v:?})"));
            }
            if !state_finite(&d) {
                bad.push(format!("non-finite (m, r, p) at ({u:?}, {v:?})"));
            }
        }
        assert!(
            bad.is_empty(),
            "{name} at {}: {} faults, first: {}",
            R::LABEL,
            bad.len(),
            bad[0]
        );
    }

    fn le<R: Q>(c: &InvariantLE<R>, u: R, v: R) -> (Decoded<R>, Outcome) {
        invariant::decode::<Defaults, R, _>(c, u, v)
    }

    fn lk<R: Q>(c: &InvariantLK<R>, u: R, v: R) -> (Decoded<R>, Outcome) {
        invariant::decode::<Defaults, R, _>(c, u, v)
    }

    fn nu_k<R: Q>(c: &Burrau<R>, u: R, v: R) -> (Decoded<R>, Outcome) {
        nu_axis::decode(c, u, v)
    }

    fn theta_k<R: Q>(c: &BurrauThetaK<R>, u: R, v: R) -> (Decoded<R>, Outcome) {
        decode_theta_k(c, u, v)
    }

    fn theta_lz<R: Q>(c: &BurrauThetaLz<R>, u: R, v: R) -> (Decoded<R>, Outcome) {
        decode_theta_lz(c, u, v)
    }

    /// `(L_z, E)` with `L_max` raised one ulp, the warp of the task's control (`raise`), through the shared blocks.
    fn le_raised<R: Q>(c: &InvariantLE<R>, u: R, v: R) -> (Decoded<R>, Outcome) {
        let t = c.0.targets(u, v);
        let lz = (u + u - R::one()) * t.l_max.up();
        let mut blocks = InvariantBlocks::<Defaults, R>::new(lz, t.k);
        let d = decode::decode_with(&mut blocks, &c.map(u, v).z);
        (d, blocks.outcome())
    }

    fn warp_off_grid<R: Q>(le_decode: WarpDecode<InvariantLE<R>, R>)
    where
        f64: From<R>,
    {
        for (k_max, gamma_k) in warp_sets() {
            for h in invariant_slices() {
                let inv = Invariant {
                    z_cfg: [R::of(h[0]), R::of(h[1])],
                    z_mass: [R::of(h[2]), R::of(h[3])],
                    k_max: R::of(k_max),
                    gamma_k: R::of(gamma_k),
                };
                check_warp(
                    &format!("(L_z, E) γ_K = {gamma_k} {h:?}"),
                    &InvariantLE(inv),
                    le_decode,
                );
                check_warp(
                    &format!("(L_z, K) γ_K = {gamma_k} {h:?}"),
                    &InvariantLK(inv),
                    lk,
                );
            }
            let nu = [R::of(EUCLID_NU_MIN.number()), R::of(EUCLID_NU_MAX.number())];
            check_warp(
                &format!("(ν, K) γ_K = {gamma_k}"),
                &Burrau {
                    nu_range: nu,
                    k_max: R::of(k_max),
                    gamma_k: R::of(gamma_k),
                },
                nu_k,
            );
            check_warp(
                &format!("Φ_θ,K γ_K = {gamma_k}"),
                &BurrauThetaK {
                    theta_range: [
                        R::of(BURRAU_THETA_MIN.number()),
                        R::of(BURRAU_THETA_MAX.number()),
                    ],
                    k_max: R::of(k_max),
                    gamma_k: R::of(gamma_k),
                },
                theta_k,
            );
        }
        check_warp(
            "Φ_θ,L_z (K, λ_L the register's; λ_L = 1 the edge)",
            &BurrauThetaLz {
                theta_range: [
                    R::of(BURRAU_THETA_MIN.number()),
                    R::of(BURRAU_THETA_MAX.number()),
                ],
                k: R::of(BURRAU_THETA_LZ_K.number()),
                lz_fraction: R::of(BURRAU_THETA_LZ_FRACTION.number()),
            },
            theta_lz,
        );
    }

    /// The check's own reach (pitfalls §9): the one-ulp warp fires at every off-grid point on the `u = 0` edge, so the
    /// count of 0 above is one the check can leave.
    fn raised_fires<R: Q>() {
        let chart = InvariantLE(Invariant {
            z_cfg: [R::zero(); 2],
            z_mass: [R::zero(); 2],
            k_max: R::of(K_MAX.number()),
            gamma_k: R::of(GAMMA_K.number()),
        });
        for (u, v) in off_grid::<R>(0x0A35_0001) {
            if u == R::zero() {
                assert_eq!(
                    le_raised(&chart, u, v).1,
                    Outcome::Infeasible,
                    "at {}: the one-ulp warp does not fire at (0, {v:?})",
                    R::LABEL
                );
            }
        }
    }

    #[test]
    fn warp_off_grid_test() {
        raised_fires::<f64>();
        raised_fires::<f32>();
        warp_off_grid::<f64>(le);
        warp_off_grid::<f32>(le);
    }

    negative_control!(
    warp_off_grid_test,
    "a warp with L_max one ulp too large fires INVARIANT_INFEASIBLE at the u = 0 edge, which the check must catch",
    expected = "INVARIANT_INFEASIBLE at",
    warp_off_grid::<f64>(le_raised)
);

    // ── 3. The mixed-axis charts at their links' closed codomain edges ─────────────────────────────────────────────────

    /// `[lo, hi]` at `R`, each end rounded toward the inside.
    fn inward<R: Q>([lo, hi]: [f64; 2]) -> [R; 2] {
        let mut a = R::of(lo);
        if a.f() < lo {
            a = a.up();
        }
        let mut b = R::of(hi);
        if b.f() > hi {
            b = b.down();
        }
        [a, b]
    }

    /// The derived axis `V` at its closed codomain `[LO, HI]` (rounded inward at f32, then widened by `widen` ulps at each
    /// end), the horizontal axis `H` a latent or derived coordinate inside its own range: at `v ∈ {0, 1}` and their
    /// neighbours, the decoder controls and the decoded `(m, r, p)` are finite and `validate` is `Valid`.
    fn closed_edge<H: Quantity, V: Quantity, R: Q>(widen: u32) -> Vec<String>
    where
        f64: From<R>,
    {
        let h_range = if H::DERIVED {
            let [lo, hi] = H::DOMAIN;
            inward::<R>([lo + (hi - lo) / 4.0, hi - (hi - lo) / 4.0])
        } else {
            [R::of(-1.0), R::of(1.0)]
        };
        let mut v_range = inward::<R>(V::DOMAIN);
        for _ in 0..widen {
            v_range = [v_range[0].down(), v_range[1].up()];
        }
        let chart = Mixed::<H, V, R>::new([R::zero(); 8], h_range, v_range);
        let z = R::of(0.0);
        let one = R::of(1.0);
        let mut bad = Vec::new();
        for u in [z, R::of(0.5), one] {
            for v in [z, z.up(), one.down(), one] {
                let at = format!(
                    "({}, {}) at {} (u, v) = ({u:?}, {v:?})",
                    H::NAME,
                    V::NAME,
                    R::LABEL
                );
                if !chart
                    .controls::<Defaults, R>(u, v)
                    .iter()
                    .all(|x| x.is_finite())
                {
                    bad.push(format!("non-finite decoder controls, {at}"));
                }
                if !state_finite(&Chart::decode::<Defaults, R>(&chart, u, v)) {
                    bad.push(format!("non-finite (m, r, p), {at}"));
                }
                if chart.validate(u.f(), v.f()) != ValidationResult::Valid {
                    bad.push(format!("forbidden, {at}"));
                }
            }
        }
        bad
    }

    fn mixed_closed_edges<R: Q>(widen: u32) -> Vec<String>
    where
        f64: From<R>,
    {
        let mut bad = Vec::new();
        bad.extend(closed_edge::<ZMu1, Alpha, R>(widen));
        bad.extend(closed_edge::<ZMu2, Beta, R>(widen));
        bad.extend(closed_edge::<Alpha, PRhoX, R>(widen));
        bad.extend(closed_edge::<Beta, PRhoY, R>(widen));
        bad.extend(closed_edge::<ZQ0, PLambdaX, R>(widen));
        bad.extend(closed_edge::<PRhoX, PLambdaY, R>(widen));
        bad.extend(closed_edge::<PRhoY, Alpha, R>(widen));
        bad.extend(closed_edge::<PLambdaX, Beta, R>(widen));
        bad
    }

    fn check_mixed(bad: Vec<String>) {
        assert!(
            bad.is_empty(),
            "{} faults at the closed codomain edges:\n{}",
            bad.len(),
            bad.join("\n")
        );
    }

    #[test]
    fn mixed_closed_edges_test() {
        check_mixed(mixed_closed_edges::<f64>(0));
        check_mixed(mixed_closed_edges::<f32>(0));
    }

    negative_control!(
    mixed_closed_edges_test,
    "a derived axis whose range reaches one ulp past its link's closed codomain is forbidden at v ∈ {0, 1}, which the check must catch",
    expected = "forbidden, (",
    check_mixed(mixed_closed_edges::<f64>(1))
);
}
