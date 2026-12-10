//! The chart system, the Question rung (systems_architecture §0; chart_decoder_contract Part 3; chart_reference §5.1):
//! a chart is a map `Φ : [0,1]² → Y` into a chart space, followed by the shared decoder `D` and canonicaliser `C`.
//! Every chart feeds the same `D ∘ C`, so adding a chart means adding a `Φ` and nothing else: no chart module holds a
//! mass, configuration or momentum decode formula, an integrator or a renderer. [`decode()`] is `D ∘ Φ` through the shared [`mod@crate::decode`], whose output is the canonical `(m, r, p)`
//! for a chart that hands the decoder latent controls; a chart that sets the configuration explicitly ([`ShapeSphere`])
//! runs the same blocks through [`Chart::decode`], then `C`, so its output is canonical too. Every `D ∘ Φ` entry, this
//! one and `energy_norm::decode_chart`, goes through [`Chart::decode`].
//!
//! **The trait** ([`Chart`]): `map`, `Φ`, generic over the float type, so the one source is monomorphised
//! as the f32 kernel and the f64 CPU reference; `forbids_energy_normalisation`; `name`, which every dump header
//! carries ([`write_dump_header`]); and `validate(u, v) -> ValidationResult`, a CPU-side f64 check
//! (inverse_encode_contract § "Chart-aware validation"), whose variants chart_reference §5.1 defines.
//!
//! **The charts, in chart_reference §5.1's order**: [`Latent`] (`latent`), then [`ShapeSphere`]
//! (`shape_sphere`), [`Burrau`] and the [`EuclidPlane`] (`burrau`) with the acute-angle charts [`BurrauThetaK`],
//! [`BurrauThetaLz`] and [`BurrauThetaDeltaM`] (`burrau_acute`), [`InvariantLE`] / [`InvariantLK`] (`invariant`) and
//! [`MassSimplex`] (`mass_simplex`), each a `Φ` beside it; and the mixed-axis charts, [`Mixed`] (`mixed`), whose two
//! axes are any two quantities, the other six frozen, with [`MixedEnergy`] and [`MixedMassRatio`] (`physical`), whose
//! vertical axis is a physical quantity.
//!
//! **Physical-quantity axes** ([`mod@energy`]): warped by default, as every chart above maps them,
//! a linear mapping an option per axis ([`Mapping`], [`Mapped`]), the warp evaluated per pixel; `PE`, which chart_reference
//! §2.1 gives no warp, refused ([`energy::written`]).
//!
//! **Hidden coordinates** ([`mod@hidden`]): the controls a chart's axes do not write and how it decodes with an offset
//! added to them, the part of tilt and slice that is the chart's own; the chart path (`engine::path`) places the pixels
//! and chooses the offsets, and a chart held by a physical construction names its hidden coordinates past the controls
//! ([`mod@construction`]).
//!
//! **Navigation stops at the edge** (`nav`): one generic stop over this trait and `validate`, keeping the
//! view's centre valid under every navigation edit, which no chart writes for itself. CPU-side, off the SPIR-V build.
//!
//! **A chart's parameters by value** ([`mod@parent`]): the words a saved curved chart keeps its parent chart as, read
//! back bit for bit ([`parent::ParentParams`]); the saved chart itself is the chart path's (`engine::path::saved`).
//!
//! **Masses come from the decode** (lowering Part 3, "Mass source"): every chart's masses are its own
//! decode's, per pixel, and each declares [`Chart::requires_per_pixel_mass`], CPU-side metadata saying whether a
//! uniform mass, `SimUniforms.m[3]`, describes its pixels for CPU consumers. The kernel reads no such uniform.
//!
//! **Axis metadata and the statistics guard** ([`AxisMeta`], [`admit_statistic`]; chart_decoder_contract Part 5): an
//! axis declares the decoder blocks it writes and whether it is annotation-only. A chart with an annotation axis is a
//! 1-swept family rendered in 2D ([`swept`], [`family_label`]): it supports per-value statistics along its swept axis
//! only, and a 2D density claim across the annotation axis is refused.
//!
//! **`system_image` and the shape-fraction guard** ([`SystemImage`], [`ChartLabel`], [`admit_shape_fraction`];
//! chart_decoder_contract Part 5; chart_reference §4.5): a chart's descriptor of how its pixels
//! fold onto distinct systems, one of the contract's four values, shown in the chart's label with the quotient it
//! covers. A shape fraction is refused on a `DoubleCover` chart, which counts each shape twice, and on a
//! ray-degenerate one, whose areas are not system fractions. The Burrau charts carry it (`burrau`, `burrau_acute`).
//!
//! **Each chart's decode** ([`ChartDecode`]): `D ∘ Φ` through the shared blocks. A chart whose `Φ` hands `D` only `z`
//! decodes by [`decode()`]; an invariant chart hands the construction its targets `(L_z, K*)` in place of the free
//! momentum block ([`invariant::decode`]). The decode stage is generic over this trait, so each chart's own decode is
//! what the kernel monomorphises.
//!
//! **The chart's parameters** are held at a float type of their own, [`Chart::Param`]: f32 in the kernel's uniform, f64
//! on the CPU. `map` is generic over any float type the parameters widen into (`From<Self::Param>`), so a chart held at
//! f32 maps at f32 on the GPU and one held at f64 maps at f64 on the CPU; narrowing f64 parameters to f32 is the CPU's
//! own step, never `map`'s.
//!
//! **The tunable link parameters** (chart_reference §0.1: `μ_max` and `q_max` are the defaults of tunable link
//! parameters "and every chart reads the active value"): [`Chart::decode_params`],
//! [`Chart::validate_params`] and [`ChartDecode::decode_at_params`] take the active values, an argument, never a
//! compiled variant; the forms without them are these at `LinkParams::DEFAULT`, bitwise. A chart whose
//! decode reads a tunable parameter (the latent, shape-sphere, invariant and mixed charts, through the mass and
//! momentum links) overrides them; one that reads none (the Burrau family and the ternary mass plot, which set their
//! masses and momenta directly) keeps the defaults, which ignore the parameters, as a [`crate::generated::links::Link`]
//! written outside the registry does.

#[cfg(not(target_arch = "spirv"))]
pub mod band;
pub mod body_plane;
pub mod burrau;
pub mod burrau_acute;
pub mod burrau_lattice;
pub mod construction;
pub mod energy;
pub mod exp_map;
#[cfg(not(target_arch = "spirv"))]
pub mod extension;
pub mod fixed_k;
pub mod hidden;
pub mod invariant;
pub mod jacobi_ac;
pub mod latent;
#[cfg(not(target_arch = "spirv"))]
pub mod lock_solve;
pub mod mass_ratio;
pub mod mass_simplex;
pub mod mixed;
#[cfg(not(target_arch = "spirv"))]
pub mod nav;
#[cfg(not(target_arch = "spirv"))]
pub mod paired;
pub mod parent;
pub mod physical;
pub mod principia_ii;
pub mod shape_sphere;
pub mod third_body;
pub mod warp;

use core::fmt;

/// The float trait [`Chart::map`] is generic over, re-exported so that a chart written outside the kernel, a
/// test's among them, names the same trait.
pub use spirv_std::num_traits::Float;

pub use body_plane::BodyPlane;
pub use burrau::{Burrau, EuclidPlane};
pub use burrau_acute::{BurrauThetaDeltaM, BurrauThetaK, BurrauThetaLz};
pub use burrau_lattice::BurrauLattice;
pub use construction::{HeldK, HeldLz, RestStart};
pub use energy::{Mapped, Mapping};
pub use fixed_k::FixedK;
pub use invariant::{InvariantLE, InvariantLK};
pub use jacobi_ac::JacobiAc;
pub use latent::Latent;
pub use mass_ratio::MassRatio;
pub use mass_simplex::MassSimplex;
pub use mixed::Mixed;
pub use physical::{MixedEnergy, MixedMassRatio};
pub use principia_ii::PrincipiaII;
pub use shape_sphere::{ShapeMap, ShapeSphere};
pub use third_body::ThirdBody;

use crate::decode::{self, Decoded};
use crate::generated::links::{LinkParams, LinkReal, Selection};
use crate::payload::PayloadReal;
use spirv_std::num_traits::FloatConst;

/// The chart registry: every chart of this crate, by its [`Chart::name`], in chart_reference §5.1's order (the module's
/// note), so that a test iterating every chart reads the set from one place (`decode_totality`). The
/// mixed-axis charts with a physical-quantity axis ([`MixedEnergy`], [`MixedMassRatio`]) are `Mixed`, by their name,
/// and an energy chart under a mapping ([`Mapped`]) is its own chart's. A saved chart ([`Saved`]) is a chart
/// of the registry too, not a name of its own: an oblique chart is `Latent`, and a curved one its parent's, under its
/// saved and new tilts.
///
/// [`BodyPlane`] (today's slice) is a `Φ` outside the `Chart` trait, so not here (`body_plane`'s note).
pub const REGISTRY: [&str; 14] = [
    "Latent",
    "ShapeSphere",
    "Burrau",
    "EuclidPlane",
    "BurrauThetaK",
    "BurrauThetaLz",
    "BurrauThetaDeltaM",
    "InvariantLE",
    "InvariantLK",
    "MassSimplex",
    "Mixed",
    "JacobiAc",
    "ThirdBody",
    "PrincipiaII",
];

/// What `Φ` hands the shared decoder (chart_reference §5.1: `ChartOut` is whatever `D` consumes). The latent chart
/// hands it the eight controls `z`; a chart that sets masses, `(α, β)`, an explicit `(ρ, λ)` or a `(L_z, K)` request
/// adds its output here with the chart.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChartOut<F> {
    /// The latent controls `z`, in the decoder's block layout.
    pub z: decode::Latent<F>,
}

/// The constraint a [`ValidationResult`] names as failed (chart_reference §5.1; inverse_encode_contract § "Chart-aware
/// validation", layers 2 and 3, in that order). Layer 1, the hypercube bounds, is the encode path's on lookup and lock,
/// never `validate`'s (chart_decoder_contract Part 3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Constraint {
    /// Layer 2, `(L_z, E)`: inside the parabola `|L_z| ≤ √(2I(E − U))`.
    LzEParabola,
    /// Layer 2, `(L_z, K)`: `K ≥ 0`.
    KNonNegative,
    /// Layer 2, `(L_z, K)`: `K ≥ L_z²/2I`.
    KAboveLzBound,
    /// Layer 2, mass simplex: every `mᵢ > 0`.
    MassPositive,
    /// Layer 2, mass simplex: `Σmᵢ = 1`.
    MassSum,
    /// Layer 2, mass simplex: the interior buffer `ε_m`, `mᵢ ≥ ε_m`.
    MassBuffer,
    /// Layer 2, shape sphere: the azimuth `θ ∈ [0, 2π)`.
    ShapeTheta,
    /// Layer 2, shape sphere: the polar angle `φ ∈ [0, π]`, no polar buffer.
    ShapePhi,
    /// Layer 2, Burrau charts: `ν ∈ (0, 1)`.
    BurrauNu,
    /// Layer 2, mixed-axis charts: a derived-quantity axis's value inside its domain, its link's codomain; each axis's
    /// own check, which the chart inherits.
    AxisDomain,
    /// Layer 2, the acute-angle Burrau charts: `θ ∈ (0, π/4]`.
    BurrauTheta,
    /// Layer 3, decode sanity: every decoded mass positive.
    DecodedMassPositive,
    /// Layer 3, decode sanity: the CoM at the origin, within tolerance.
    ComAtOrigin,
    /// Layer 3, decode sanity: the total momentum zero, within tolerance.
    MomentumZero,
}

/// What [`Chart::validate`] returns for a chart point `(u, v)` (chart_reference §5.1). On a failure the chart
/// gives the first preferred remedy that keeps the IC the one intended: project, then clamp, then reject
/// (inverse_encode_contract § "Chart-aware validation", "On failure").
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ValidationResult {
    /// `(u, v)` passes every layer-2 and layer-3 constraint of the chart.
    Valid,
    /// `(u, v)` fails `failed`; `(u, v)` here is the nearest point of the chart's feasible region, where lookup and
    /// lock commit, and notify.
    Project { u: f64, v: f64, failed: Constraint },
    /// `(u, v)` fails `failed`; each out-of-range coordinate is snapped to its boundary, `(u, v)` here, and `moved`
    /// says which of `u`, `v` moved, for `lookup_clamped` and the display of the moved coordinates.
    Clamp {
        u: f64,
        v: f64,
        moved: [bool; 2],
        failed: Constraint,
    },
    /// `(u, v)` is refused, with an error naming `failed`: projecting or clamping would give a qualitatively different
    /// IC from the one intended.
    Reject { failed: Constraint },
}

/// How a chart stands to a held `L_z`.
/// Its discriminant is a `u32`: the kernel's SPIR-V has no 8-bit integers (no `OpCapability Int8`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum LzHold {
    /// `L_z` is free: the hold's rotation applies after the decode.
    Free,
    /// `L_z` is an axis: any hold on it is refused, `Some(0)` included.
    Axis,
    /// The chart holds `L_z` by its construction: the rotation never runs after it, since it would move a `K` axis.
    Construction,
}

/// A chart (chart_reference §5.1).
pub trait Chart {
    /// The float type the chart's parameters are held at: f32 in the kernel, f64 on the CPU.
    type Param: Copy;

    /// `Φ : [0,1]² → chart space`, generic over the float type: instantiated at f32 by the kernel and at f64 on
    /// the CPU, from this one source.
    fn map<F: Float + From<Self::Param>>(&self, u: F, v: F) -> ChartOut<F>;

    /// Whether the chart forbids energy normalisation (chart_reference §0.6): `true` where energy is a chart
    /// coordinate or is enforced by the momentum construction.
    fn forbids_energy_normalisation(&self) -> bool {
        false
    }

    /// How the chart stands to a held `L_z` ([`LzHold`]).
    fn lz_hold(&self) -> LzHold {
        LzHold::Free
    }

    /// Whether `L_z` is an axis of the chart, so that a hold on it is refused.
    fn forbids_lz_hold(&self) -> bool {
        self.lz_hold() == LzHold::Axis
    }

    /// The chart's name, written in every dump header ([`write_dump_header`]).
    fn name(&self) -> &str;

    /// Each axis's extension type past `[0,1]`, `[s, t]`, below and above (chart_decoder_contract Part 3's four types):
    /// what the axis does where the view reaches past the chart's square. The default, bounded on every side, is what
    /// an axis that declares nothing gets: past its edge the pixel is the domain's end, hatched. A chart declares
    /// affine, periodic or pole-crossing only where its formula continues, wraps or crosses a pole.
    fn axis_extension(&self) -> [energy::Sides; 2] {
        [energy::Sides::both(energy::ExtensionType::Bounded); 2]
    }

    /// Each axis's primary range `[lo, hi]` in chart coordinates, beside its type: affine unbounded, every other
    /// type its chart's `[0, 1]` span (one period of a periodic axis, pole to pole of a pole-crossing one, the
    /// domain of a bounded one). The area statistics count a pixel only where every axis is inside its range.
    fn primary_range(&self) -> [[f64; 2]; 2] {
        energy::primary_range(self.axis_extension())
    }

    /// Whether the chart's masses vary per pixel, so that a uniform mass (`SimUniforms.m[3]`) does not describe its
    /// pixels and the integrator must not read one (inverse_encode_contract § "Chart-aware validation", the chart
    /// flags): true for the ternary mass plot, the Burrau family and a mixed-axis chart with a mass axis.
    /// CPU-side metadata only (lowering Part 3): the masses always come from the chart's own decode. Every chart in this
    /// crate declares it; the default, `true`, trusts no uniform mass.
    fn requires_per_pixel_mass(&self) -> bool {
        true
    }

    /// Whether `Φ` at `(u, v)` is finite, a CPU-side f64 check: the navigation stop's (`nav`), a centre whose `Φ` is
    /// not finite failing. By default `map`'s output; a chart that builds a block outside `map` and whose
    /// `validate` does not decode overrides it to check that block too: the shape sphere's explicit configuration and
    /// momenta ([`ShapeSphere`]), the invariant charts' construction, read through layer 3 on the f64 decode
    /// ([`InvariantLE`], `crate::chart::nav`'s note).
    fn phi_finite(&self, u: f64, v: f64) -> bool
    where
        f64: From<Self::Param>,
    {
        self.map::<f64>(u, v).z.z.iter().all(|x| x.is_finite())
    }

    /// The chart's domain function, a CPU-side f64 check: inverse_encode_contract § "Chart-aware validation"'s
    /// layers 2 and 3 at `(u, v)`, at the default parameters.
    fn validate(&self, u: f64, v: f64) -> ValidationResult;

    /// [`Chart::validate`] at the tunable parameters `p`, the active values (the module's note): a chart whose check
    /// reads one, a momentum axis's domain `[−q_max, q_max]`, overrides it; by default the check reads none.
    fn validate_params(&self, u: f64, v: f64, _p: &LinkParams<f64>) -> ValidationResult {
        self.validate(u, v)
    }

    /// `D ∘ Φ` at `(u, v)` under the link selection `S`, through the shared decoder. By default the latent controls
    /// `map` hands over, decoded by the shared [`mod@crate::decode`]; a chart whose output those controls cannot carry,
    /// an explicit configuration, overrides it with the same shared blocks ([`ShapeSphere`]).
    #[inline]
    fn decode<S, R>(&self, u: R, v: R) -> Decoded<R>
    where
        Self: Sized,
        S: Selection,
        R: LinkReal + PayloadReal + From<Self::Param>,
    {
        decode::decode::<S, R>(&self.map(u, v).z)
    }

    /// `D ∘ Φ` at `(u, v)` under `S` at the tunable parameters `p`, the active values (the module's note). A chart whose
    /// decode reads one overrides it, its [`Chart::decode`] then this at `LinkParams::DEFAULT`; by default the decode
    /// reads none, and this is [`Chart::decode`].
    #[inline]
    fn decode_params<S, R>(&self, u: R, v: R, _p: &LinkParams<R>) -> Decoded<R>
    where
        Self: Sized,
        S: Selection,
        R: LinkReal + PayloadReal + From<Self::Param>,
    {
        self.decode::<S, R>(u, v)
    }
}

/// `D ∘ Φ` at `(u, v)` under the link selection `S`: the chart's output through the shared decoder, which no chart
/// re-implements.
#[inline]
pub fn decode<S, R, C>(chart: &C, u: R, v: R) -> Decoded<R>
where
    S: Selection,
    R: LinkReal + PayloadReal + From<C::Param>,
    C: Chart,
{
    chart.decode::<S, R>(u, v)
}

/// A chart's decode, `D ∘ Φ` at `(u, v)` under the link selection `S`, through the shared blocks: the
/// decode stage's ([`crate::stage::decode::sample`]).
pub trait ChartDecode: Chart {
    /// The chart's decode at `(u, v)`.
    fn decode_at<S, R>(&self, u: R, v: R) -> Decoded<R>
    where
        S: Selection,
        R: LinkReal + PayloadReal + invariant::WarpReal + From<Self::Param>;

    /// The chart's decode at `(u, v)` at the tunable parameters `p` (the module's note): a chart whose decode reads one
    /// overrides it; by default it reads none, and this is [`ChartDecode::decode_at`].
    #[inline]
    fn decode_at_params<S, R>(&self, u: R, v: R, _p: &LinkParams<R>) -> Decoded<R>
    where
        S: Selection,
        R: LinkReal + PayloadReal + invariant::WarpReal + From<Self::Param>,
    {
        self.decode_at::<S, R>(u, v)
    }
}

impl<P: Copy> ChartDecode for Latent<P> {
    /// [`decode()`]: the shared decoder on `Φ`'s `z`.
    #[inline]
    fn decode_at<S, R>(&self, u: R, v: R) -> Decoded<R>
    where
        S: Selection,
        R: LinkReal + PayloadReal + invariant::WarpReal + From<P>,
    {
        decode::<S, R, Self>(self, u, v)
    }

    /// [`Chart::decode_params`]: the shared decoder on `Φ`'s `z` at `p`.
    #[inline]
    fn decode_at_params<S, R>(&self, u: R, v: R, p: &LinkParams<R>) -> Decoded<R>
    where
        S: Selection,
        R: LinkReal + PayloadReal + invariant::WarpReal + From<P>,
    {
        Chart::decode_params::<S, R>(self, u, v, p)
    }
}

impl<P: principia_ii::Held> ChartDecode for PrincipiaII<P> {
    /// [`decode()`]: the shared decoder on the converted controls.
    #[inline]
    fn decode_at<S, R>(&self, u: R, v: R) -> Decoded<R>
    where
        S: Selection,
        R: LinkReal + PayloadReal + invariant::WarpReal + From<P>,
    {
        decode::<S, R, Self>(self, u, v)
    }

    /// [`Chart::decode_params`]: the shared decoder on the converted controls at `p`.
    #[inline]
    fn decode_at_params<S, R>(&self, u: R, v: R, p: &LinkParams<R>) -> Decoded<R>
    where
        S: Selection,
        R: LinkReal + PayloadReal + invariant::WarpReal + From<P>,
    {
        Chart::decode_params::<S, R>(self, u, v, p)
    }
}

impl<P: Copy> ChartDecode for InvariantLE<P> {
    /// [`invariant::decode`]: the construction's outcome is returned beside the decode, its tag carried in
    /// [`Decoded::degenerate`] (`invariant`'s note).
    #[inline]
    fn decode_at<S, R>(&self, u: R, v: R) -> Decoded<R>
    where
        S: Selection,
        R: LinkReal + PayloadReal + invariant::WarpReal + From<P>,
    {
        invariant::decode::<S, R, Self>(self, u, v).0
    }

    /// [`invariant::decode_params`] at `p`.
    #[inline]
    fn decode_at_params<S, R>(&self, u: R, v: R, p: &LinkParams<R>) -> Decoded<R>
    where
        S: Selection,
        R: LinkReal + PayloadReal + invariant::WarpReal + From<P>,
    {
        invariant::decode_params::<S, R, Self>(self, u, v, p).0
    }
}

impl<P: Copy> ChartDecode for InvariantLK<P> {
    /// [`invariant::decode`], as for [`InvariantLE`].
    #[inline]
    fn decode_at<S, R>(&self, u: R, v: R) -> Decoded<R>
    where
        S: Selection,
        R: LinkReal + PayloadReal + invariant::WarpReal + From<P>,
    {
        invariant::decode::<S, R, Self>(self, u, v).0
    }

    /// [`invariant::decode_params`] at `p`.
    #[inline]
    fn decode_at_params<S, R>(&self, u: R, v: R, p: &LinkParams<R>) -> Decoded<R>
    where
        S: Selection,
        R: LinkReal + PayloadReal + invariant::WarpReal + From<P>,
    {
        invariant::decode_params::<S, R, Self>(self, u, v, p).0
    }
}

impl<P: Copy + FloatConst> ChartDecode for ShapeSphere<P> {
    /// The chart's own [`Chart::decode`]: the configuration set explicitly, then `C` (`shape_sphere`'s note).
    #[inline]
    fn decode_at<S, R>(&self, u: R, v: R) -> Decoded<R>
    where
        S: Selection,
        R: LinkReal + PayloadReal + invariant::WarpReal + From<P>,
    {
        Chart::decode::<S, R>(self, u, v)
    }

    /// The chart's own [`Chart::decode_params`] at `p`.
    #[inline]
    fn decode_at_params<S, R>(&self, u: R, v: R, p: &LinkParams<R>) -> Decoded<R>
    where
        S: Selection,
        R: LinkReal + PayloadReal + invariant::WarpReal + From<P>,
    {
        Chart::decode_params::<S, R>(self, u, v, p)
    }
}

impl<P: Copy> ChartDecode for Burrau<P>
where
    f64: From<P>,
{
    /// [`burrau::decode`]: the construction's outcome is returned beside the decode, its tag carried in
    /// [`Decoded::degenerate`], as for the invariant charts.
    #[inline]
    fn decode_at<S, R>(&self, u: R, v: R) -> Decoded<R>
    where
        S: Selection,
        R: LinkReal + PayloadReal + invariant::WarpReal + From<P>,
    {
        burrau::decode(self, u, v).0
    }
}

impl<P: Copy> ChartDecode for EuclidPlane<P>
where
    f64: From<P>,
{
    /// The chart's own [`Chart::decode`], [`burrau::decode_plane`]: the Burrau system at `ν(v)`, at rest; `u` is not
    /// read.
    #[inline]
    fn decode_at<S, R>(&self, u: R, v: R) -> Decoded<R>
    where
        S: Selection,
        R: LinkReal + PayloadReal + invariant::WarpReal + From<P>,
    {
        Chart::decode::<S, R>(self, u, v)
    }
}

/// The decoder blocks an axis writes, its block-touch set (chart_decoder_contract Part 5): empty for an annotation axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockTouch {
    /// The configuration block.
    pub config: bool,
    /// The momentum block.
    pub momentum: bool,
    /// The mass block.
    pub mass: bool,
}

impl BlockTouch {
    /// Whether the set is empty.
    #[inline]
    pub fn is_empty(&self) -> bool {
        !(self.config | self.momentum | self.mass)
    }
}

/// The per-axis metadata the validator and the statistics read (chart_decoder_contract Part 5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AxisMeta {
    /// The blocks the axis writes.
    pub touches: BlockTouch,
    /// Annotation-only: the axis drives no IC degree of freedom, a display and landmark coordinate the decoder ignores.
    pub annotation: bool,
}

/// One of a chart's two axes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    /// The horizontal axis, `u`.
    Horizontal,
    /// The vertical axis, `v`.
    Vertical,
}

/// A quantitative statistic asked of a chart's pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Statistic {
    /// A per-value statistic along one axis: at each value of that axis, a statistic over the pixels there.
    PerValue(Axis),
    /// A 2D density claim: an area fraction or density over both axes of the chart.
    Density2D,
}

/// Why [`admit_statistic`] refused a statistic.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatisticRefused {
    /// A 2D density across an annotation axis, which drives no degree of freedom (chart_decoder_contract Part 5).
    DensityAcrossAnnotation,
    /// A per-value statistic along an annotation axis: every value of it is the same family.
    AlongAnnotation,
    /// A shape fraction on a `DoubleCover` chart, which covers each shape twice, as two labelled systems.
    ShapeFractionOnDoubleCover,
    /// A shape fraction on a ray-degenerate chart, whose areas are not system fractions (chart_decoder_contract Part 5).
    ShapeFractionOnRayDegenerate,
}

/// The metadata of `axis` among `axes`, `[horizontal, vertical]`.
#[inline]
fn meta(axes: [AxisMeta; 2], axis: Axis) -> AxisMeta {
    match axis {
        Axis::Horizontal => axes[0],
        Axis::Vertical => axes[1],
    }
}

/// The statistics guard (chart_decoder_contract Part 5): on a chart with an annotation axis, only
/// per-value statistics along a swept axis are admitted; a 2D density, and a per-value statistic along the annotation
/// axis, are refused. A chart with no annotation axis admits both.
pub fn admit_statistic(axes: [AxisMeta; 2], statistic: Statistic) -> Result<(), StatisticRefused> {
    match statistic {
        Statistic::Density2D if axes[0].annotation | axes[1].annotation => {
            Err(StatisticRefused::DensityAcrossAnnotation)
        }
        Statistic::PerValue(axis) if meta(axes, axis).annotation => {
            Err(StatisticRefused::AlongAnnotation)
        }
        _ => Ok(()),
    }
}

/// How many of the chart's axes are swept, not annotation-only: 2 for a 2-swept chart, 1 for a 1-swept family rendered
/// in 2D (chart_decoder_contract Part 5).
pub fn swept(axes: [AxisMeta; 2]) -> u32 {
    (!axes[0].annotation) as u32 + (!axes[1].annotation) as u32
}

/// The label a chart with these axes carries for its well-posedness (chart_decoder_contract Part 5: a chart with an
/// annotation axis "must be labelled as such").
pub fn family_label(axes: [AxisMeta; 2]) -> &'static str {
    match swept(axes) {
        2 => "2-swept chart",
        1 => "1-swept family rendered in 2D",
        _ => "no swept axis",
    }
}

/// How a chart's address map folds onto distinct systems: the `system_image` descriptor (chart_decoder_contract Part 5,
/// its four values).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemImage {
    /// Every pixel is a distinct system.
    Bijective,
    /// A fixed finite number `n` of pixels share each system. Not the shape sphere's spherical map, which is the whole
    /// sphere, each pixel its own system.
    NToOne(u32),
    /// Each shape is covered twice, as two labelled systems: the full-range Burrau chart, where the leg swap relabels
    /// the bodies.
    DoubleCover,
    /// Whole lines of pixels map to the same system.
    RayDegenerate,
}

impl fmt::Display for SystemImage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SystemImage::Bijective => f.write_str("bijective"),
            SystemImage::NToOne(n) => write!(f, "{n}-to-1"),
            SystemImage::DoubleCover => f.write_str("DoubleCover"),
            SystemImage::RayDegenerate => f.write_str("ray-degenerate"),
        }
    }
}

/// A chart's label (chart_reference §4.5: "label each chart with the quotient it covers"): its name, its
/// [`SystemImage`] and, in words, the quotient that value covers. It displays as `<name> · system_image <value> ·
/// <quotient>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChartLabel<'a> {
    /// The chart's [`Chart::name`].
    pub name: &'a str,
    /// The chart's `system_image`.
    pub image: SystemImage,
    /// The quotient the chart covers, in words.
    pub quotient: &'static str,
}

impl fmt::Display for ChartLabel<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} · system_image {} · {}",
            self.name, self.image, self.quotient
        )
    }
}

/// The shape-fraction guard (chart_reference §4.5; chart_decoder_contract Part 5): a fraction of shapes taken
/// over a chart's pixels is refused on a [`SystemImage::DoubleCover`] chart, which counts each shape twice, and on a
/// [`SystemImage::RayDegenerate`] one, whose areas are not system fractions; a bijective or n-to-1 chart admits it.
pub fn admit_shape_fraction(image: SystemImage) -> Result<(), StatisticRefused> {
    match image {
        SystemImage::DoubleCover => Err(StatisticRefused::ShapeFractionOnDoubleCover),
        SystemImage::RayDegenerate => Err(StatisticRefused::ShapeFractionOnRayDegenerate),
        SystemImage::Bijective | SystemImage::NToOne(_) => Ok(()),
    }
}

/// Writes a dump's header, which stamps the chart's [`Chart::name`] (chart_reference §5.1): the line
/// `chart: <name>`.
pub fn write_dump_header<W: fmt::Write, C: Chart>(out: &mut W, chart: &C) -> fmt::Result {
    writeln!(out, "chart: {}", chart.name())
}
