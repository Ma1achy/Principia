//! The chart side of the field's seam: what decodes a sample's chart point.
//!
//! The march above the dispatch asks a [`Decode`] for a sample's IC and knows no chart. [`Held`] is the chart a sim key
//! names ([`crate::contract::sim_config::ChartId`]) at f32, the precision the GPU's uniform reads; every chart decodes by
//! the CPU's f64 evaluation of the widened parameters, under the key's held `L_z` where it names one; with none, a rest
//! start stays at rest. The GPU survey marches the starts this decode gives, so it is every backend's decode.
//!
//! **What the key adds to a chart.** A curved chart ([`Curved`]) is decoded with the key's links (their selection and
//! parameters, [`super::links::select`]), each physical-quantity axis's mapping (`Chart.mapping`), and its own tilt
//! (the chart id's [`ChartTilt`]): the kernel's wrapper that holds the chart's hidden coordinates (`Mapped`, `RestStart`,
//! `HeldLz`, `HeldK`) decodes the pixel the tilt places, with the tilt's hidden offsets added. A key with none of these
//! off its default decodes the bare chart under the default links, today's decode bit for bit.
//!
//! **One window.** The sim key's window is the one window on the chart's own coordinates. The third-body chart is built
//! with its own window the identity (centre and half `½`: `ξ = u`, `η = v` exactly in f64), so the key's window alone
//! places a sample on the `(ξ, η)` plane. Don't give the chart a window of its own as well: the two would compose.

use kernel::chart::hidden::{Shift, Tiltable};
use kernel::chart::invariant::Invariant;
use kernel::chart::shape_sphere::ShapeMap;
use kernel::chart::{
    BurrauThetaDeltaM, BurrauThetaK, BurrauThetaLz, Chart, ChartDecode, HeldK, HeldLz, InvariantLE,
    Latent, Mapped, Mapping, MassSimplex, RestStart, ShapeSphere, SideRatio, SuvakovPlane,
    ThirdBody, ValidationResult,
};
use kernel::decode::degenerate::Degenerate;
use kernel::decode::Decoded;
use kernel::generated::links::{Defaults, LinkParams, Selection};
use kernel::stage::decode::DecodeOut;

use super::links::{select, WithLinks};
use super::FieldError;
use crate::chart_validate::validate_holds;
use crate::contract::sim_config::{ChartId, ChartTilt, KernelVariant, Links, SimConfig};
use crate::decode_dispatch::decode_held_with;
use crate::first_slice::SliceChart;
use crate::path::{Pivoted, SliderSpan};

/// What decodes a chart point `uv` to the IC the field marches, at f64.
pub trait Decode: Send + Sync {
    /// The decode at `uv` under `key` (its kernel variant and the chart's held `L_z` are read).
    fn decode(&self, uv: [f64; 2], key: &SimConfig) -> Result<DecodeOut<f64>, FieldError>;
}

impl<C: SliceChart + Send + Sync> Decode for C {
    fn decode(&self, uv: [f64; 2], key: &SimConfig) -> Result<DecodeOut<f64>, FieldError> {
        decode_held_with::<C, Defaults>(self, uv, key, None, key.chart.lz_star.map(narrowed))
            .map_err(|e| FieldError::Decode(e.0))
    }
}

/// The held `L_z` as the GPU's uniform carries it, an f32 widened back: the CPU and the dispatch hold one number.
fn narrowed(lz: f64) -> f64 {
    f64::from(lz as f32)
}

/// The third-body plane at rest with `masses`, held at f32 with its own window the identity.
pub fn third_body(masses: [f64; 3]) -> ThirdBody<f32> {
    ThirdBody {
        m: masses.map(|x| x as f32),
        q: [0.0; 4],
        centre: [0.5; 2],
        half: [0.5; 2],
    }
}

/// The side-ratio plane at rest with `masses`, held at f32 with its own window the identity.
pub fn side_ratio(masses: [f64; 3]) -> SideRatio<f32> {
    SideRatio {
        m: masses.map(|x| x as f32),
        centre: [0.5; 2],
        half: [0.5; 2],
    }
}

/// The Šuvakov plane at middle mass `m3`, held at f32 with its own window the identity: the chart's `(p₁, p₂)` is the
/// view's `(u, v)`, and the key's window alone places a sample on the velocity plane.
pub fn suvakov_plane(m3: f64) -> SuvakovPlane<f32> {
    SuvakovPlane {
        m3: m3 as f32,
        centre: [0.5; 2],
        half: [0.5; 2],
    }
}

/// The shape sphere a key names: the spherical map at `I = 1`, phase 0, the slice centre's masses and momenta. The
/// exponential map's frame is not read under the spherical map; it is the identity frame so the chart is one value.
pub fn shape_sphere<P: Copy>(z_mass: [P; 2], z_mom: [P; 4], zero: P, one: P) -> ShapeSphere<P> {
    ShapeSphere {
        map: ShapeMap::Spherical,
        n0: [zero, zero, one],
        e1: [one, zero, zero],
        e2: [zero, one, zero],
        scale: one,
        inertia: one,
        phase: zero,
        z_mass,
        z_mom,
    }
}

/// A curved chart: the registered chart, its axes' mappings, and its tilt placed about its pivot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Curved<C> {
    /// The chart, at f32.
    pub chart: C,
    /// Each axis's mapping, `[horizontal, vertical]`; an axis that is no physical quantity reads none.
    pub mapping: [Mapping; 2],
    /// The tilt's placement of a pixel; `None` untilted.
    pub tilt: Option<Pivoted>,
}

/// A registered chart and the kernel wrapper that holds its hidden coordinates at the slice centre, built for the link
/// selection `S`: the wrapper's decode at a zero offset is the chart's own.
pub trait Curve: Copy + Send + Sync {
    /// The chart today's decode reads.
    type Bare: SliceChart + Send + Sync;
    /// The wrapper, under the selection `S`.
    type As<S: Selection>: Tiltable<Param = f32> + ChartDecode<Param = f32>;
    /// The bare chart.
    fn bare(&self) -> Self::Bare;
    /// The wrapper under `mapping`.
    fn wrap<S: Selection>(&self, mapping: [Mapping; 2]) -> Self::As<S>;
}

impl Curve for InvariantLE<f32> {
    type Bare = Self;
    type As<S: Selection> = Mapped<InvariantLE<f32>, S>;
    fn bare(&self) -> Self {
        *self
    }
    fn wrap<S: Selection>(&self, mapping: [Mapping; 2]) -> Self::As<S> {
        Mapped::new(*self, mapping)
    }
}

impl Curve for MassSimplex<f32> {
    type Bare = Self;
    type As<S: Selection> = RestStart<MassSimplex<f32>, f32>;
    fn bare(&self) -> Self {
        *self
    }
    fn wrap<S: Selection>(&self, _: [Mapping; 2]) -> Self::As<S> {
        RestStart::new(*self)
    }
}

impl Curve for BurrauThetaDeltaM<f32> {
    type Bare = Self;
    type As<S: Selection> = RestStart<BurrauThetaDeltaM<f32>, f32>;
    fn bare(&self) -> Self {
        *self
    }
    fn wrap<S: Selection>(&self, _: [Mapping; 2]) -> Self::As<S> {
        RestStart::new(*self)
    }
}

impl Curve for BurrauThetaK<f32> {
    type Bare = Self;
    type As<S: Selection> = HeldLz<BurrauThetaK<f32>, f32>;
    fn bare(&self) -> Self {
        *self
    }
    /// The held `L_z` at 0, the `K` axis (vertical) under its mapping.
    fn wrap<S: Selection>(&self, mapping: [Mapping; 2]) -> Self::As<S> {
        HeldLz {
            mapping: mapping[1],
            ..HeldLz::new(*self)
        }
    }
}

impl Curve for HeldK<f32> {
    type Bare = BurrauThetaLz<f32>;
    type As<S: Selection> = HeldK<f32>;
    fn bare(&self) -> BurrauThetaLz<f32> {
        self.chart
    }
    /// The held `K`'s mode is the vertical (`L_z`) axis's mapping, as `kernel::chart::HeldK::mapping` reads it: it
    /// changes nothing until a tilt reaches the held `K`.
    fn wrap<S: Selection>(&self, mapping: [Mapping; 2]) -> Self::As<S> {
        HeldK {
            mapping: mapping[1],
            ..*self
        }
    }
}

impl Curve for ShapeSphere<f32> {
    type Bare = Self;
    type As<S: Selection> = ShapeSphere<f32>;
    fn bare(&self) -> Self {
        *self
    }
    fn wrap<S: Selection>(&self, _: [Mapping; 2]) -> Self::As<S> {
        *self
    }
}

/// The chart a sim key names, at f32.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Held {
    /// The latent chart of the key's plane.
    Latent(Latent<f32>),
    /// The `(L_z, E)` chart over one frozen shape.
    InvariantLe(Curved<InvariantLE<f32>>),
    /// The mass simplex at one Burrau shape.
    MassSimplex(Curved<MassSimplex<f32>>),
    /// The third-body plane at rest.
    ThirdBody(ThirdBody<f32>),
    /// The side-ratio plane at rest.
    SideRatio(SideRatio<f32>),
    /// The Šuvakov plane at one middle mass.
    SuvakovPlane(SuvakovPlane<f32>),
    /// The acute-angle Burrau chart `Φ_θ,K`.
    BurrauThetaK(Curved<BurrauThetaK<f32>>),
    /// `Φ_θ,L_z`, holding its `K` under the key's warp.
    BurrauThetaLz(Curved<HeldK<f32>>),
    /// The δm strip.
    BurrauThetaDeltaM(Curved<BurrauThetaDeltaM<f32>>),
    /// The shape sphere.
    ShapeSphere(Curved<ShapeSphere<f32>>),
}

/// Refuses the masses of a plane at rest that are not positive and normalised. A normalised key sums to 1 to the rounding
/// of its own division, a few ulps; a ratio like 3:4:5 is refused, so two spellings of one system are never two keys.
fn check_masses(masses: [f64; 3]) -> Result<(), FieldError> {
    let sum = masses[0] + masses[1] + masses[2];
    let positive = masses.iter().all(|m| m.is_finite() && *m > 0.0);
    if positive && (sum - 1.0).abs() <= 4.0 * f64::EPSILON {
        return Ok(());
    }
    Err(FieldError::Decode(format!(
        "the masses {masses:?} are not positive and normalised to sum 1"
    )))
}

/// The tilt `t` of a chart whose f64 form is `chart`, placed about its pivot; an error where a target is no hidden
/// coordinate of the chart, or the tilt is not finite.
fn placed<C: SliderSpan>(chart: &C, t: Option<&ChartTilt>) -> Result<Option<Pivoted>, FieldError> {
    let Some(t) = t.filter(|t| !t.untilted()) else {
        return Ok(None);
    };
    let finite = [t.tau1, t.tau2, t.pivot[0], t.pivot[1]]
        .iter()
        .all(|x| x.is_finite());
    let span = |k: u32| chart.slider_span(k);
    match (finite, span(t.x), span(t.y)) {
        (true, Some(sx), Some(sy)) => Ok(Some(Pivoted::new(
            &t.spec(),
            t.pivot,
            t.pivot,
            [-0.0, -0.0],
            [sx, sy],
        ))),
        (false, ..) => Err(FieldError::Decode(format!("the tilt {t:?} is not finite"))),
        _ => Err(FieldError::Decode(format!(
            "the tilt's targets {} and {} are not both hidden coordinates of {}",
            t.x,
            t.y,
            chart.name()
        ))),
    }
}

/// `chart` at f32 with `mapping` and the placement of the tilt `t` its f64 form `wide` gives.
fn curved<C, W: SliderSpan>(
    chart: C,
    wide: &W,
    mapping: [Mapping; 2],
    t: Option<&ChartTilt>,
) -> Result<Curved<C>, FieldError> {
    Ok(Curved {
        chart,
        mapping,
        tilt: placed(wide, t)?,
    })
}

impl Held {
    /// The chart `sim` names, each parameter rounded once to f32; an error for a third-body key whose masses are not
    /// positive, finite and summing to 1 (one spelling per sim: [`ChartId::third_body`] normalises), and for a tilt into
    /// a coordinate the chart does not hide.
    pub fn of(sim: &SimConfig) -> Result<Self, FieldError> {
        let narrow = |x: f64| x as f32;
        let mapping = sim.chart.mapping.map(Mapping::from);
        let tilt = sim.chart.id.tilt();
        Ok(match sim.chart.id {
            ChartId::Latent => Held::Latent(super::latent(sim)),
            ChartId::InvariantLe {
                z_cfg,
                z_mass,
                k_max,
                gamma_k,
                ..
            } => {
                let wide = InvariantLE(Invariant {
                    z_cfg,
                    z_mass,
                    k_max,
                    gamma_k,
                });
                let chart = InvariantLE(Invariant {
                    z_cfg: z_cfg.map(narrow),
                    z_mass: z_mass.map(narrow),
                    k_max: narrow(k_max),
                    gamma_k: narrow(gamma_k),
                });
                let wide = Mapped::<_, Defaults>::new(wide, mapping);
                Held::InvariantLe(curved(chart, &wide, mapping, tilt)?)
            }
            ChartId::MassSimplex { nu0, eps_m, .. } => {
                let wide = RestStart::new(MassSimplex { nu0, eps_m });
                let chart = MassSimplex {
                    nu0: narrow(nu0),
                    eps_m: narrow(eps_m),
                };
                Held::MassSimplex(curved(chart, &wide, mapping, tilt)?)
            }
            ChartId::ThirdBody { masses } => {
                check_masses(masses)?;
                Held::ThirdBody(third_body(masses))
            }
            ChartId::SideRatio { masses } => {
                check_masses(masses)?;
                Held::SideRatio(side_ratio(masses))
            }
            ChartId::SuvakovPlane { m3 } => {
                if ChartId::suvakov_plane(m3).is_none() || !(m3 as f32).is_normal() {
                    return Err(FieldError::Decode(format!(
                        "the Šuvakov plane's middle mass {m3} is not positive and normal at f32"
                    )));
                }
                Held::SuvakovPlane(suvakov_plane(m3))
            }
            ChartId::BurrauThetaK {
                theta_range,
                k_max,
                gamma_k,
                ..
            } => {
                let wide = HeldLz {
                    mapping: mapping[1],
                    ..HeldLz::new(BurrauThetaK {
                        theta_range,
                        k_max,
                        gamma_k,
                    })
                };
                let chart = BurrauThetaK {
                    theta_range: theta_range.map(narrow),
                    k_max: narrow(k_max),
                    gamma_k: narrow(gamma_k),
                };
                Held::BurrauThetaK(curved(chart, &wide, mapping, tilt)?)
            }
            ChartId::BurrauThetaLz {
                theta_range,
                k,
                lz_fraction,
                held_k: [k_max, gamma_k],
                ..
            } => {
                let wide = HeldK {
                    mapping: mapping[1],
                    ..HeldK::new(
                        BurrauThetaLz {
                            theta_range,
                            k,
                            lz_fraction,
                        },
                        k_max,
                        gamma_k,
                    )
                };
                let chart = HeldK {
                    mapping: mapping[1],
                    ..HeldK::new(
                        BurrauThetaLz {
                            theta_range: theta_range.map(narrow),
                            k: narrow(k),
                            lz_fraction: narrow(lz_fraction),
                        },
                        narrow(k_max),
                        narrow(gamma_k),
                    )
                };
                Held::BurrauThetaLz(curved(chart, &wide, mapping, tilt)?)
            }
            ChartId::BurrauThetaDeltaM {
                theta_range,
                m_target,
                ..
            } => {
                let wide = RestStart::new(BurrauThetaDeltaM {
                    theta_range,
                    m_target,
                });
                let chart = BurrauThetaDeltaM {
                    theta_range: theta_range.map(narrow),
                    m_target: m_target.map(narrow),
                };
                Held::BurrauThetaDeltaM(curved(chart, &wide, mapping, tilt)?)
            }
            ChartId::ShapeSphere { z_mass, z_mom, .. } => {
                let wide = shape_sphere(z_mass, z_mom, 0.0, 1.0);
                let chart = shape_sphere(z_mass.map(narrow), z_mom.map(narrow), 0.0, 1.0);
                Held::ShapeSphere(curved(chart, &wide, mapping, tilt)?)
            }
        })
    }

    /// The refusal of the key's held `L_z` on this chart, raised once where the field is made rather than at each sample:
    /// a chart with `L_z` as an axis takes none, and a target must be finite.
    pub fn check_hold(&self, lz_star: Option<f64>) -> Result<(), FieldError> {
        let refused = |r: crate::chart_validate::Refusal| FieldError::Decode(r.to_string());
        match self {
            Held::Latent(c) => validate_holds(c, None, lz_star),
            Held::InvariantLe(c) => validate_holds(&c.chart, None, lz_star),
            Held::MassSimplex(c) => validate_holds(&c.chart, None, lz_star),
            Held::ThirdBody(c) => validate_holds(c, None, lz_star),
            Held::SideRatio(c) => validate_holds(c, None, lz_star),
            Held::SuvakovPlane(c) => validate_holds(c, None, lz_star),
            Held::BurrauThetaK(c) => validate_holds(&c.chart, None, lz_star),
            Held::BurrauThetaLz(c) => validate_holds(&c.chart.chart, None, lz_star),
            Held::BurrauThetaDeltaM(c) => validate_holds(&c.chart, None, lz_star),
            Held::ShapeSphere(c) => validate_holds(&c.chart, None, lz_star),
        }
        .map_err(refused)
    }

    /// The latent chart, where the key names it.
    pub fn latent(&self) -> Option<&Latent<f32>> {
        match self {
            Held::Latent(c) => Some(c),
            _ => None,
        }
    }
}

/// The name of a construction chart's physical hidden coordinate `k` (`ν₀`, the held `L_z`, the held `K`); `None` for a
/// latent control or any other index.
pub fn physical_name(k: u32) -> Option<&'static str> {
    use kernel::chart::construction::{HELD_K, HELD_LZ, NU0};
    match k {
        NU0 => Some("ν₀"),
        HELD_LZ => Some("L_z"),
        HELD_K => Some("K"),
        _ => None,
    }
}

/// The hidden coordinates `sim`'s chart can tilt into, each one a tilt into which the field takes: of the eight latent
/// controls, then the construction charts' physical ones, in that order. Empty on a chart that holds no tilt.
pub fn targets(sim: &SimConfig) -> Vec<u32> {
    use kernel::chart::construction::{HELD_K, HELD_LZ, NU0};
    let latent = crate::contract::sim_config::LATENT_DIM as u32;
    (0..latent)
        .chain([NU0, HELD_LZ, HELD_K])
        .filter(|&k| {
            let probe = ChartTilt {
                tau1: 1.0,
                tau2: 0.0,
                map: crate::contract::sim_config::TiltMap::Sheet,
                x: k,
                y: k,
                pivot: [0.5, 0.5],
            };
            let mut s = sim.clone();
            match s.chart.id.with_tilt(Some(probe)) {
                Some(id) => {
                    s.chart.id = id;
                    Held::of(&s).is_ok()
                }
                None => false,
            }
        })
        .collect()
}

/// The decode of one pixel of a curved chart under the selection the key names.
struct Pixel<'a, C> {
    curved: &'a Curved<C>,
    uv: [f64; 2],
    params: LinkParams<f64>,
    lz_star: Option<f64>,
}

impl<C: Curve> WithLinks for Pixel<'_, C> {
    type Out = Result<DecodeOut<f64>, FieldError>;

    fn with<S: Selection>(self) -> Self::Out {
        let chart = self.curved.chart.wrap::<S>(self.curved.mapping);
        validate_holds(&chart, None, self.lz_star)
            .map_err(|r| FieldError::Decode(r.to_string()))?;
        let [u, v] = self.uv;
        let decoded = match &self.curved.tilt {
            None => chart.decode_at_params::<S, f64>(u, v, &self.params),
            Some(tilt) => {
                let at = tilt.place(u, v);
                let ([x, y], two) = tilt.targets();
                let shift = Shift::pair(x, at.offsets[0], y, at.offsets[1], two);
                let [a, b] = at.point;
                // The check the path's lock runs before its shifted decode, at f64 as this decode runs: a tilt can
                // carry a hidden value or the placed point out of the family (`ν₀ + d` outside (0, 1)), which the
                // decode does not tag. Don't march it: such a cell is no system.
                match chart.validate_shifted(a, b, &shift, &self.params) {
                    ValidationResult::Valid => {
                        chart.decode_shifted::<S, f64>(a, b, &shift, &self.params)
                    }
                    _ => {
                        let (_, [pa, pb], _) = tilt.pivot();
                        return Ok(refused(chart.decode_at_params::<S, f64>(
                            pa,
                            pb,
                            &self.params,
                        )));
                    }
                }
            }
        };
        let (d, _) = kernel::decode::hold::apply_shared(
            decoded,
            None,
            chart.forbids_energy_normalisation(),
            self.lz_star,
            chart.lz_hold(),
        );
        Ok(DecodeOut {
            ic: d.ic,
            descriptor: d.descriptor,
            degenerate: d.degenerate,
        })
    }
}

/// The chart's own check of one pixel of a curved chart under the selection the key names, placed as [`Pixel`] places
/// its decode.
struct Check<'a, C> {
    curved: &'a Curved<C>,
    uv: [f64; 2],
    params: LinkParams<f64>,
}

impl<C: Curve> WithLinks for Check<'_, C> {
    type Out = ValidationResult;

    fn with<S: Selection>(self) -> Self::Out {
        let chart = self.curved.chart.wrap::<S>(self.curved.mapping);
        let [u, v] = self.uv;
        match &self.curved.tilt {
            None => chart.validate_params(u, v, &self.params),
            Some(tilt) => {
                let at = tilt.place(u, v);
                let ([x, y], two) = tilt.targets();
                let shift = Shift::pair(x, at.offsets[0], y, at.offsets[1], two);
                let [a, b] = at.point;
                chart.validate_shifted(a, b, &shift, &self.params)
            }
        }
    }
}

/// A cell the chart refuses, as the march takes it: tagged with the kernel's label for a target the chart cannot
/// realise, so the field draws it as no system and counts it with the decode failures, never as an outcome. Its IC is
/// `at_pivot`, the decode at the pivot, which is finite, so the label is the tag's and not a non-finite decode's.
fn refused(at_pivot: Decoded<f64>) -> DecodeOut<f64> {
    DecodeOut {
        ic: at_pivot.ic,
        descriptor: at_pivot.descriptor,
        degenerate: Some(Degenerate::InvariantInfeasible),
    }
}

impl<C: Curve> Curved<C> {
    /// Whether the key adds nothing to the chart: no tilt, every axis warped, the default links.
    pub(crate) fn own(&self, key: &SimConfig) -> bool {
        self.tilt.is_none()
            && self.mapping == [Mapping::Warped; 2]
            && key.links == Links::defaults()
    }
}

impl<C: Curve> Curved<C> {
    fn validate(&self, uv: [f64; 2], key: &SimConfig) -> Result<ValidationResult, FieldError> {
        let check = Check {
            curved: self,
            uv,
            params: key.links.link_params(),
        };
        select(&key.links, check).map_err(FieldError::Decode)
    }
}

impl Held {
    /// The chart's own domain check ([`Chart::validate`], the function lookup and lock call) at the chart point `uv`,
    /// under the links, mapping and tilt [`Decode::decode`] reads from `key`. A failure is not always a pixel with no
    /// system: past the δm strip's ends the decode still draws one.
    pub fn validate(&self, uv: [f64; 2], key: &SimConfig) -> Result<ValidationResult, FieldError> {
        let [u, v] = uv;
        let params = key.links.link_params();
        match self {
            Held::Latent(c) => Ok(c.validate_params(u, v, &params)),
            Held::InvariantLe(c) => c.validate(uv, key),
            Held::MassSimplex(c) => c.validate(uv, key),
            Held::ThirdBody(c) => Ok(c.validate_params(u, v, &params)),
            Held::SideRatio(c) => Ok(c.validate_params(u, v, &params)),
            Held::SuvakovPlane(c) => Ok(c.validate_params(u, v, &params)),
            Held::BurrauThetaK(c) => c.validate(uv, key),
            Held::BurrauThetaLz(c) => c.validate(uv, key),
            Held::BurrauThetaDeltaM(c) => c.validate(uv, key),
            Held::ShapeSphere(c) => c.validate(uv, key),
        }
    }
}

impl<C: Curve> Decode for Curved<C> {
    fn decode(&self, uv: [f64; 2], key: &SimConfig) -> Result<DecodeOut<f64>, FieldError> {
        let lz_star = key.chart.lz_star.map(narrowed);
        if self.own(key) {
            return Decode::decode(&self.chart.bare(), uv, key);
        }
        if key.kernel_variant != KernelVariant::Physics {
            return Err(FieldError::Decode(format!(
                "kernel variant {:?}: only the physics kernel decodes",
                key.kernel_variant
            )));
        }
        let pixel = Pixel {
            curved: self,
            uv,
            params: key.links.link_params(),
            lz_star,
        };
        select(&key.links, pixel).map_err(FieldError::Decode)?
    }
}

impl Decode for Held {
    fn decode(&self, uv: [f64; 2], key: &SimConfig) -> Result<DecodeOut<f64>, FieldError> {
        match self {
            Held::Latent(c) => {
                if key.links == Links::defaults() {
                    return Decode::decode(c, uv, key);
                }
                let pixel = Latents {
                    chart: c,
                    uv,
                    params: key.links.link_params(),
                    lz_star: key.chart.lz_star.map(narrowed),
                    key,
                };
                select(&key.links, pixel).map_err(FieldError::Decode)?
            }
            Held::InvariantLe(c) => c.decode(uv, key),
            Held::MassSimplex(c) => c.decode(uv, key),
            Held::ThirdBody(c) => Decode::decode(c, uv, key),
            Held::SideRatio(c) => Decode::decode(c, uv, key),
            Held::SuvakovPlane(c) => Decode::decode(c, uv, key),
            Held::BurrauThetaK(c) => c.decode(uv, key),
            Held::BurrauThetaLz(c) => c.decode(uv, key),
            Held::BurrauThetaDeltaM(c) => c.decode(uv, key),
            Held::ShapeSphere(c) => c.decode(uv, key),
        }
    }
}

/// The decode of one pixel of the latent chart under the selection the key names: its tilt is its basis.
struct Latents<'a> {
    chart: &'a Latent<f32>,
    uv: [f64; 2],
    params: LinkParams<f64>,
    lz_star: Option<f64>,
    key: &'a SimConfig,
}

impl WithLinks for Latents<'_> {
    type Out = Result<DecodeOut<f64>, FieldError>;

    fn with<S: Selection>(self) -> Self::Out {
        if self.key.kernel_variant != KernelVariant::Physics {
            return Err(FieldError::Decode(format!(
                "kernel variant {:?}: only the physics kernel decodes",
                self.key.kernel_variant
            )));
        }
        validate_holds(self.chart, None, self.lz_star)
            .map_err(|r| FieldError::Decode(r.to_string()))?;
        let [u, v] = self.uv;
        let decoded = self.chart.decode_at_params::<S, f64>(u, v, &self.params);
        let (d, _) = kernel::decode::hold::apply_shared(
            decoded,
            None,
            self.chart.forbids_energy_normalisation(),
            self.lz_star,
            self.chart.lz_hold(),
        );
        Ok(DecodeOut {
            ic: d.ic,
            descriptor: d.descriptor,
            degenerate: d.degenerate,
        })
    }
}

#[cfg(test)]
#[path = "chart_tests.rs"]
mod tests;
