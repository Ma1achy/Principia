//! The acute-angle Burrau charts and the strips (chart_reference §4.5):
//! `Φ_θ,K` ([`BurrauThetaK`], which is the bifurcation strip `Φ_strip,K`), `Φ_θ,L_z` ([`BurrauThetaLz`]) and the δm
//! strip `Φ_strip,δm` ([`BurrauThetaDeltaM`]). Each is an ordinary chart map into the shared decoder, through the
//! `ν` axis's blocks (`super::burrau`): no Burrau-specific integrator or renderer.
//!
//! **The acute-angle axis** ([`nu_of`], [`theta_of`]; §4.5). `θ ∈ (0, π/2)` is horizontal,
//! `θ(u) = θ_min + (θ_max − θ_min)·u`, its range proposed in the constants register, and the system is
//! the `ν` axis's embed at `ν(θ) = sec θ − tan θ`, evaluated as `cos θ/(1 + sin θ)`, the same function, which cancels
//! nowhere on `(0, π/2)`. It inverts `θ(ν) = atan2(1 − ν², 2ν)` ([`super::burrau::acute_angle`]) there, onto
//! `ν ∈ (0, 1)`: `θ = π/4` is the isosceles triangle `ν = √2 − 1`, `θ → 0` is `a → 0` and `θ → π/2` is `b → 0`, and the
//! classical point `ν = 1/2` is `θ = arctan(3/4)`. `θ` and `π/2 − θ` are the same triangle with its legs swapped, which
//! under the Burrau masses (`mᵢ` the opposite side) swaps bodies 1 and 2: two labelled systems. A range reaching both
//! sides of `π/4` covers a shape twice ([`theta_image`]: [`SystemImage::DoubleCover`], the quotient "shape ×
//! labelling", [`ChartLabel`]); the leg swap is the charts' declared symmetry for the display's symmetry filter
//! (`engine::chart_authoring::symmetry`), which shows each pair once.
//!
//! **`Φ_θ,K`** ([`BurrauThetaK`]). `K(v) = K_max·v^γ_K`, the invariant warp's ([`super::invariant::kinetic`]; its
//! `K_max` and `γ_K` the constants register's), and the momenta §2.2's construction at `(L_z = 0, K(v))`, under the
//! expansion seed `w = r/√I`, as on the `(ν, K)` chart.
//!
//! **`Φ_θ,L_z`** ([`BurrauThetaLz`]). `K` fixed and `L_z(v) = (2v − 1)·λ_L·L_max(K)`, `λ_L ∈ (0, 1]`, both
//! the constants register's: a band symmetric about 0 inside the feasible `|L_z| ≤ √(2IK)`, `I = 1`. `L_max` is the
//! warp's ([`super::invariant::l_max`]), held to `L_max² ≤ 2K` exactly, and `|(2v − 1)·λ_L| ≤ 1` after rounding on
//! `[0, 1]`, so `L_z² ≤ 2K` and the construction is feasible at every `(u, v) ∈ [0,1]²`, the edges included.
//!
//! **The δm strip** ([`BurrauThetaDeltaM`], [`DeltaMBlocks`]). `m(u, v) = (1 − v)·m_Burrau(ν(θ(u))) + v·m_target`, the
//! target by default equal masses ([`BurrauThetaDeltaM::equal_masses`]), the momenta zero. The triangle is the Burrau
//! one at `ν(θ(u))`; only the masses are blended, and its Jacobi vectors are taken under the blended masses,
//! `ρ = r₁ − r₀ = (a/c, 0)` and `λ = r₂ − r₀₁ = (−(m₁/M₀₁)·a/c, b/c)` ([`jacobi`]). The `v = 0` row's masses are the
//! Burrau masses and the `v = 1` row's `m_target`, exactly: `1·x + 0·y = x` and `0·x + 1·y = y` in floating point.
//!
//! **Into the shared decoder**, as on the `ν` axis's charts: `Φ`'s [`ChartOut`] is the zero vector, unread. `Φ_θ,K`
//! and `Φ_θ,L_z` decode by [`decode_theta_k`] and [`decode_theta_lz`], whose construction's exact-sign arithmetic
//! every payload float type has ([`crate::real::IeeeBits`]'s bound), as on the `(ν, K)` chart: each overrides
//! [`Chart::decode`] with its own, which its [`ChartDecode`] calls too; the δm strip overrides [`Chart::decode`] with
//! [`decode_delta_m`]. All three are the Burrau family, whose masses vary per pixel, and declare
//! [`Chart::requires_per_pixel_mass`] (inverse_encode_contract § "Chart-aware validation", the chart flags). Energy is the construction's on `Φ_θ,K` and `Φ_θ,L_z`, which forbid
//! `η_E` (chart_reference §0.6); the δm strip is a rest start and allows it, as the Euclid plane does.
//!
//! **Validation** (chart_reference §5.1). Layer 2: `θ ∈ (0, π/2)` ([`Constraint::BurrauTheta`]), whose failure is
//! rejected: past `θ = 0` the mass `m₂ ∝ a` and past `π/2` the mass `m₁ ∝ b` is zero or negative, so neither clamping nor
//! projecting keeps the IC the one intended. Then each chart's vertical constraint:
//! `Φ_θ,K`'s `K ≥ 0`, `v < 0` projected to `v = 0`, the rest start ([`Constraint::KNonNegative`]); `Φ_θ,L_z`'s
//! `K ≥ L_z²/2I`, an infeasible `v` projected to the nearest feasible one at the same `θ` and `K`
//! ([`Constraint::KAboveLzBound`]); the δm strip's `mᵢ > 0` on the blended masses, whose failure, a zero or negative
//! mass, is rejected ([`Constraint::MassPositive`]). Layer 3 on the f64 decode: every decoded mass positive
//! ([`Constraint::DecodedMassPositive`]; `θ` so small that `ν` rounds to 1 gives `a = 0`), then the positions and
//! momenta finite, as on the `ν` axis's charts.
//!
//! **Past `[0,1]²`** each axis's extension type is chart_reference §5.4's: `θ` and `K` bounded, `L_z`
//! and δm affine. `Φ_θ,K`'s are declared by `super::energy::Mapped`'s `extension`; `Φ_θ,L_z`'s and the δm strip's
//! are not yet declared, and this module declares none.

use spirv_std::num_traits::Float;

use super::burrau::{
    self, embed, lerp, refuse, sanity, select, system_config, system_masses, unread, BurrauBlocks,
};
use super::hidden::narrow;
use super::invariant::{self, WarpReal};
use super::{
    AxisMeta, BlockTouch, Chart, ChartDecode, ChartLabel, ChartOut, Constraint, SystemImage,
    ValidationResult,
};
use crate::burrau::{Convention, System, CONVENTION, CONVENTION_STATEMENT};
use crate::decode::config::Config;
use crate::decode::invariant::{infeasible, no_construction, Outcome};
use crate::decode::mass::Masses;
use crate::decode::momentum::Momentum;
use crate::decode::{self, descriptor, Blocks, Decoded, Ic};
use crate::generated::links::{LinkReal, Selection};
use crate::payload::{ICDescriptorOf, PayloadReal};
use crate::Real;

/// `ν(θ) = sec θ − tan θ`, evaluated as `cos θ/(1 + sin θ)` (the module's note).
#[inline]
pub fn nu_of<R: Float + Real>(theta: R) -> R {
    Real::cosine(theta) / (R::one() + Real::sine(theta))
}

/// `θ(ν) = atan2(1 − ν², 2ν)`, the inverse of [`nu_of`] on `(0, π/2)` (§4.3; [`burrau::acute_angle`]).
#[inline]
pub fn theta_of<R: Float + Real>(nu: R) -> R {
    burrau::acute_angle(nu)
}

/// `θ(u) = θ_min + (θ_max − θ_min)·u` on `theta_range`.
#[inline]
fn theta_at<F: Float + From<P>, P: Copy>(theta_range: [P; 2], u: F) -> F {
    let wide = <F as From<P>>::from;
    lerp(wide(theta_range[0]), wide(theta_range[1]), u)
}

/// Layer 2's `θ ∈ (0, π/2)`, tested as `θ ≤ π/2` narrowed: f64's `π/2` lies below `π/2`, a real system with `b > 0`;
/// f32's lies above, where `ν < 0`, and layer 3 refuses its negative mass.
#[inline]
pub(super) fn in_range<F: Float>(theta: F) -> bool {
    theta > F::zero() && theta <= narrow(core::f64::consts::FRAC_PI_2)
}

/// The `system_image` of an acute-angle chart on `[θ_min, θ_max]`: [`SystemImage::DoubleCover`] where
/// `θ_min < π/4 < θ_max`, the range reaching both leg orderings, else [`SystemImage::Bijective`] (as
/// [`burrau::nu_image`] on the `ν` axis).
#[inline]
pub fn theta_image(theta_range: [f64; 2]) -> SystemImage {
    let fixed = core::f64::consts::FRAC_PI_4;
    if theta_range[0] < fixed && fixed < theta_range[1] {
        SystemImage::DoubleCover
    } else {
        SystemImage::Bijective
    }
}

/// The axis metadata of `θ`: it writes the configuration and the masses, through `ν`.
#[inline]
fn theta_axis() -> AxisMeta {
    AxisMeta {
        touches: BlockTouch {
            config: true,
            momentum: false,
            mass: true,
        },
        annotation: false,
    }
}

/// The axis metadata of a vertical axis writing only `momentum` (`K`, `L_z`) or only the masses (δm).
#[inline]
fn vertical_axis(momentum: bool) -> AxisMeta {
    AxisMeta {
        touches: BlockTouch {
            config: false,
            momentum,
            mass: !momentum,
        },
        annotation: false,
    }
}

/// The acute-angle charts' label: `name`, [`theta_image`] of the range, and its quotient.
#[inline]
fn theta_label<P: Copy>(name: &str, theta_range: [P; 2]) -> ChartLabel<'_>
where
    f64: From<P>,
{
    burrau::label(name, theta_image(theta_range.map(f64::from)))
}

/// Layer 3 on the decode `d`, at f64 or at a view's own precision (the module's note): the decoded masses positive, then [`sanity`].
pub fn decoded_sanity<R: LinkReal + PayloadReal>(d: &Decoded<R>) -> Option<Constraint> {
    if d.ic.m.iter().all(|&m| m > R::zero()) {
        sanity(d)
    } else {
        Some(Constraint::DecodedMassPositive)
    }
}

/// `validate`'s first steps on every acute-angle chart: `Some` of the result where `u` or `v` is not finite (naming
/// `vertical`, the vertical axis' constraint, where only `v` is not), or where `θ(u)` is outside `(0, π/2)`.
fn reject_early(theta: f64, u: f64, v: f64, vertical: Constraint) -> Option<ValidationResult> {
    if !(u.is_finite() && v.is_finite()) {
        return Some(ValidationResult::Reject {
            failed: select(u.is_finite(), vertical, Constraint::BurrauTheta),
        });
    }
    (!in_range(theta)).then_some(ValidationResult::Reject {
        failed: Constraint::BurrauTheta,
    })
}

// ── Φ_θ,K ───────────────────────────────────────────────────────────────────────────────────────────────────────────

/// `Φ_θ,K`, the bifurcation strip `Φ_strip,K` (chart_reference §4.5): `θ(u)` on `theta_range`, `K(v) = K_max·v^γ_K`,
/// `L_z = 0`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BurrauThetaK<P> {
    /// `[θ_min, θ_max]`, inside `(0, π/2)`.
    pub theta_range: [P; 2],
    /// `K_max > 0`, the kinetic energy at `v = 1`.
    pub k_max: P,
    /// `γ_K ≥ 1`, the warp's exponent.
    pub gamma_k: P,
}

impl<P: Copy> BurrauThetaK<P> {
    /// `θ(u) = θ_min + (θ_max − θ_min)·u`.
    #[inline]
    pub fn theta<F: Float + From<P>>(&self, u: F) -> F {
        theta_at(self.theta_range, u)
    }

    /// `ν(θ(u))`.
    #[inline]
    pub fn nu<F: Float + Real + From<P>>(&self, u: F) -> F {
        nu_of(self.theta(u))
    }

    /// `K(v) = K_max·v^γ_K`.
    #[inline]
    pub fn kinetic<F: Float + Real + From<P>>(&self, v: F) -> F {
        let wide = <F as From<P>>::from;
        invariant::kinetic(wide(self.k_max), wide(self.gamma_k), v)
    }

    /// The convention the chart's systems are stated in: the normalised one (chart_reference §4.2).
    #[inline]
    pub fn convention(&self) -> Convention {
        CONVENTION
    }

    /// [`BurrauThetaK::convention`] in words.
    #[inline]
    pub fn convention_statement(&self) -> &'static str {
        CONVENTION_STATEMENT
    }

    /// The axes' metadata: `θ` writes the configuration and the masses, `K` the momenta; the chart is 2-swept.
    #[inline]
    pub fn axes(&self) -> [AxisMeta; 2] {
        [theta_axis(), vertical_axis(true)]
    }

    /// The chart's `system_image`, [`theta_image`] of its range.
    #[inline]
    pub fn system_image(&self) -> SystemImage
    where
        f64: From<P>,
    {
        theta_image(self.theta_range.map(f64::from))
    }
}

impl<P: Copy> BurrauThetaK<P>
where
    f64: From<P>,
{
    /// The chart's label: its name, [`theta_image`] of its range, and its quotient.
    #[inline]
    pub fn label(&self) -> ChartLabel<'_> {
        theta_label(self.name(), self.theta_range)
    }
}

impl<P: Copy> BurrauThetaK<P>
where
    f64: From<P>,
{
    /// The check without layer 3: `θ` in range, finiteness, and `K ≥ 0`, a `v` below 0 projected to 0.
    pub(super) fn check_axes(&self, u: f64, v: f64) -> ValidationResult {
        if let Some(r) = reject_early(self.theta(u), u, v, Constraint::KNonNegative) {
            return r;
        }
        if v < 0.0 {
            return ValidationResult::Project {
                u,
                v: 0.0,
                failed: Constraint::KNonNegative,
            };
        }
        ValidationResult::Valid
    }
}

impl<P: Copy> Chart for BurrauThetaK<P>
where
    f64: From<P>,
{
    type Param = P;

    /// The zero vector, unread (the module's note).
    #[inline]
    fn map<F: Float + From<P>>(&self, _u: F, _v: F) -> ChartOut<F> {
        unread()
    }

    /// The construction holds `L_z`.
    fn lz_hold(&self) -> crate::chart::LzHold {
        crate::chart::LzHold::Construction
    }

    /// `true`: the construction fixes the energy (chart_reference §0.6).
    fn forbids_energy_normalisation(&self) -> bool {
        true
    }

    fn name(&self) -> &str {
        "BurrauThetaK"
    }

    /// `true`: the Burrau masses follow `ν(θ(u))`.
    fn requires_per_pixel_mass(&self) -> bool {
        true
    }

    /// [`decode_theta_k`] at `(u, v)`, the construction's outcome dropped, as [`ChartDecode::decode_at`] decodes it: the
    /// masses follow `ν(θ(u))`. `S` is not read, as there.
    #[inline]
    fn decode<S, R>(&self, u: R, v: R) -> Decoded<R>
    where
        S: Selection,
        R: LinkReal + PayloadReal + From<P>,
    {
        decode_theta_k(self, u, v).0
    }

    /// Layer 2's `θ ∈ (0, π/2)` and `K ≥ 0`, then layer 3 on the f64 decode (the module's note).
    fn validate(&self, u: f64, v: f64) -> ValidationResult {
        refuse(u, v, self.check_axes(u, v), |a, b| {
            decoded_sanity(&decode_theta_k(self, a, b).0)
        })
    }
}

/// `D ∘ Φ_θ,K` at `(u, v)`: the embed at `ν(θ(u))`, §2's construction at `L_z = 0`, `K* = K(v)`, under the seed in
/// force; and the construction's outcome.
#[inline]
pub fn decode_theta_k<R, P>(chart: &BurrauThetaK<P>, u: R, v: R) -> (Decoded<R>, Outcome)
where
    R: LinkReal + PayloadReal + WarpReal + From<P>,
    P: Copy,
{
    decode_theta_k_lz(chart, u, R::zero(), chart.kinetic(v))
}

/// [`decode_theta_k`] with the construction at the held `L_z = lz` in place of 0, the chart's hidden coordinate, and
/// `K* = k` in place of `K(v)`, the row its mode gives (`super::construction`).
#[inline]
pub fn decode_theta_k_lz<R, P>(chart: &BurrauThetaK<P>, u: R, lz: R, k: R) -> (Decoded<R>, Outcome)
where
    R: LinkReal + PayloadReal + WarpReal + From<P>,
    P: Copy,
{
    let nu = chart.nu(u);
    let mut blocks = BurrauBlocks::new(embed(nu), lz, k);
    let decoded = decode::decode_with(&mut blocks, &unread().z);
    (decoded, blocks.outcome())
}

impl<P: Copy> ChartDecode for BurrauThetaK<P>
where
    f64: From<P>,
{
    /// [`decode_theta_k`]: the construction's outcome is returned beside the decode, its tag carried in
    /// [`Decoded::degenerate`], as for the `(ν, K)` chart.
    #[inline]
    fn decode_at<S, R>(&self, u: R, v: R) -> Decoded<R>
    where
        S: Selection,
        R: LinkReal + PayloadReal + WarpReal + From<P>,
    {
        decode_theta_k(self, u, v).0
    }
}

// ── Φ_θ,L_z ─────────────────────────────────────────────────────────────────────────────────────────────────────────

/// `Φ_θ,L_z` (chart_reference §4.5): `θ(u)` on `theta_range`, `K` fixed, `L_z(v) = (2v − 1)·λ_L·L_max(K)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BurrauThetaLz<P> {
    /// `[θ_min, θ_max]`, inside `(0, π/2)`.
    pub theta_range: [P; 2],
    /// The fixed kinetic energy `K > 0`.
    pub k: P,
    /// `λ_L ∈ (0, 1]`: the `L_z` range is `[−λ_L·√(2IK), λ_L·√(2IK)]`.
    pub lz_fraction: P,
}

impl<P: Copy> BurrauThetaLz<P> {
    /// `θ(u) = θ_min + (θ_max − θ_min)·u`.
    #[inline]
    pub fn theta<F: Float + From<P>>(&self, u: F) -> F {
        theta_at(self.theta_range, u)
    }

    /// `ν(θ(u))`.
    #[inline]
    pub fn nu<F: Float + Real + From<P>>(&self, u: F) -> F {
        nu_of(self.theta(u))
    }

    /// The fixed `K`.
    #[inline]
    pub fn kinetic<F: Float + From<P>>(&self) -> F {
        <F as From<P>>::from(self.k)
    }

    /// The band's half-width `λ_L·L_max(K)`, `L_max(K) = √(2IK)` held to `L_max² ≤ 2K` ([`invariant::l_max`]).
    #[inline]
    pub fn lz_max<F: WarpReal + From<P>>(&self) -> F {
        self.band(self.kinetic::<F>())
    }

    /// `L_z(v) = (2v − 1)·λ_L·L_max(K)`.
    #[inline]
    pub fn lz<F: WarpReal + From<P>>(&self, v: F) -> F {
        self.lz_at(v, self.kinetic::<F>())
    }

    /// `L_z(v)` on the band of `K = k`, the pixel's own under a warped tilt.
    #[inline]
    pub fn lz_at<F: WarpReal + From<P>>(&self, v: F, k: F) -> F {
        (v + v - F::one()) * self.band(k)
    }

    /// `λ_L·L_max(k)`, the half-width of the band of `K = k`.
    #[inline]
    fn band<F: WarpReal + From<P>>(&self, k: F) -> F {
        <F as From<P>>::from(self.lz_fraction) * invariant::l_max(k)
    }

    /// The convention the chart's systems are stated in: the normalised one (chart_reference §4.2).
    #[inline]
    pub fn convention(&self) -> Convention {
        CONVENTION
    }

    /// [`BurrauThetaLz::convention`] in words.
    #[inline]
    pub fn convention_statement(&self) -> &'static str {
        CONVENTION_STATEMENT
    }

    /// The axes' metadata: `θ` writes the configuration and the masses, `L_z` the momenta; the chart is 2-swept.
    #[inline]
    pub fn axes(&self) -> [AxisMeta; 2] {
        [theta_axis(), vertical_axis(true)]
    }

    /// The chart's `system_image`, [`theta_image`] of its range.
    #[inline]
    pub fn system_image(&self) -> SystemImage
    where
        f64: From<P>,
    {
        theta_image(self.theta_range.map(f64::from))
    }
}

impl<P: WarpReal> BurrauThetaLz<P>
where
    f64: From<P>,
{
    /// The chart's label: its name, [`theta_image`] of its range, and its quotient.
    #[inline]
    pub fn label(&self) -> ChartLabel<'_> {
        theta_label(self.name(), self.theta_range)
    }

    /// Whether `L_z(v)` is infeasible at the fixed `K`, by the construction's exact test, at f64.
    #[inline]
    fn lz_infeasible(&self, v: f64) -> bool {
        infeasible(1.0, self.kinetic::<f64>(), self.lz(v))
    }

    /// What leaves no system at the targets `(lz, k)` of a tilted pixel at `u`: no construction there by §2.2's exact
    /// test, a `K*` with no finite double included, or layer 3 on the pixel's own decode.
    pub(super) fn refused_at(&self, u: f64, lz: f64, k: f64) -> Option<Constraint> {
        if no_construction(k, lz) {
            return Some(Constraint::KAboveLzBound);
        }
        decoded_sanity(&decode_theta_lz_at(self, u, lz, k).0)
    }

    /// The check of a tilted pixel by value at `(u, v)`: the chart's `θ` and finiteness, then `refused`, the pixel's
    /// own ([`Tiltable::refusal`](super::hidden::Tiltable::refusal)), not the centre's. Nothing is projected: the tilted
    /// view has no point to project to.
    pub(super) fn validate_at(
        &self,
        u: f64,
        v: f64,
        refused: Option<Constraint>,
    ) -> ValidationResult {
        let failed = Constraint::KAboveLzBound;
        match (reject_early(self.theta(u), u, v, failed), refused) {
            (Some(early), _) => early,
            (None, Some(failed)) => ValidationResult::Reject { failed },
            (None, None) => ValidationResult::Valid,
        }
    }

    /// The feasible `v` nearest an infeasible `v` (the module's note): the band's edge on `v`'s side,
    /// `½ ± ½/λ_L`, stepped toward `½` while the exact test still finds it infeasible, eight steps at most; the
    /// clamped `v`, inside `[0, 1]` and so feasible, where those do not suffice. With `λ_L ≤ 1` the upper edge is at
    /// least 1 and the lower at most 0, so each step toward `½` is a step toward 0 ([`WarpReal::below`]).
    fn nearest_feasible(&self, v: f64) -> f64 {
        let half = 0.5;
        let reach = half / <f64 as From<P>>::from(self.lz_fraction);
        let mut edge = select(v > half, half + reach, half - reach);
        for _ in 0..8 {
            if !self.lz_infeasible(edge) {
                return edge;
            }
            edge = edge.below();
        }
        v.clamp(0.0, 1.0)
    }
}

impl<P: WarpReal> Chart for BurrauThetaLz<P>
where
    f64: From<P>,
{
    type Param = P;

    /// The zero vector, unread (the module's note).
    #[inline]
    fn map<F: Float + From<P>>(&self, _u: F, _v: F) -> ChartOut<F> {
        unread()
    }

    /// `L_z` is the vertical axis.
    fn lz_hold(&self) -> crate::chart::LzHold {
        crate::chart::LzHold::Axis
    }

    /// `true`: the construction fixes the energy (chart_reference §0.6).
    fn forbids_energy_normalisation(&self) -> bool {
        true
    }

    fn name(&self) -> &str {
        "BurrauThetaLz"
    }

    /// `true`: the Burrau masses follow `ν(θ(u))`.
    fn requires_per_pixel_mass(&self) -> bool {
        true
    }

    /// [`decode_theta_lz`] at `(u, v)`, the construction's outcome dropped, as [`ChartDecode::decode_at`] decodes it: the
    /// masses follow `ν(θ(u))`. `S` is not read, as there.
    #[inline]
    fn decode<S, R>(&self, u: R, v: R) -> Decoded<R>
    where
        S: Selection,
        R: LinkReal + PayloadReal + From<P>,
    {
        decode_theta_lz(self, u, v).0
    }

    /// Layer 2's `θ ∈ (0, π/2)` and `K ≥ L_z²/2I`, then layer 3 on the f64 decode (the module's note).
    fn validate(&self, u: f64, v: f64) -> ValidationResult {
        if let Some(r) = reject_early(self.theta(u), u, v, Constraint::KAboveLzBound) {
            return r;
        }
        let t = select(self.lz_infeasible(v), self.nearest_feasible(v), v);
        // A `K` with no construction on any row at the chart's own precision; at f64, layer 3 reads the tag.
        let no_row = no_construction(self.kinetic::<P>(), P::zero());
        match decoded_sanity(&decode_theta_lz(self, u, t).0) {
            Some(failed) => ValidationResult::Reject { failed },
            None if no_row => ValidationResult::Reject {
                failed: Constraint::KAboveLzBound,
            },
            None if t != v => ValidationResult::Project {
                u,
                v: t,
                failed: Constraint::KAboveLzBound,
            },
            None => ValidationResult::Valid,
        }
    }
}

/// `D ∘ Φ_θ,L_z` at `(u, v)`: the embed at `ν(θ(u))`, §2's construction at `L_z(v)`, `K* = K`, under the expansion seed;
/// and the construction's outcome.
#[inline]
pub fn decode_theta_lz<R, P>(chart: &BurrauThetaLz<P>, u: R, v: R) -> (Decoded<R>, Outcome)
where
    R: LinkReal + PayloadReal + WarpReal + From<P>,
    P: Copy,
{
    decode_theta_lz_at(chart, u, chart.lz(v), chart.kinetic())
}

/// [`decode_theta_lz`] with the construction at `(L_z, K*) = (lz, k)`, the held `K` tilted and the band its mode gives
/// (`super::construction`).
#[inline]
pub fn decode_theta_lz_at<R, P>(
    chart: &BurrauThetaLz<P>,
    u: R,
    lz: R,
    k: R,
) -> (Decoded<R>, Outcome)
where
    R: LinkReal + PayloadReal + WarpReal + From<P>,
    P: Copy,
{
    let nu = chart.nu(u);
    let mut blocks = BurrauBlocks::new(embed(nu), lz, k);
    let decoded = decode::decode_with(&mut blocks, &unread().z);
    (decoded, blocks.outcome())
}

impl<P: WarpReal> ChartDecode for BurrauThetaLz<P>
where
    f64: From<P>,
{
    /// [`decode_theta_lz`]: the construction's outcome is returned beside the decode, its tag carried in
    /// [`Decoded::degenerate`], as for the `(ν, K)` chart.
    #[inline]
    fn decode_at<S, R>(&self, u: R, v: R) -> Decoded<R>
    where
        S: Selection,
        R: LinkReal + PayloadReal + WarpReal + From<P>,
    {
        decode_theta_lz(self, u, v).0
    }
}

// ── The δm strip ────────────────────────────────────────────────────────────────────────────────────────────────────

/// The δm bifurcation strip `Φ_strip,δm` (chart_reference §4.5): `θ(u)` on `theta_range`, the masses
/// `(1 − v)·m_Burrau(ν(θ(u))) + v·m_target`, at rest.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BurrauThetaDeltaM<P> {
    /// `[θ_min, θ_max]`, inside `(0, π/2)`.
    pub theta_range: [P; 2],
    /// `m_target`, the masses at `v = 1`, summing to 1; equal masses by default ([`BurrauThetaDeltaM::equal_masses`]).
    pub m_target: [P; 3],
}

impl<P: Float> BurrauThetaDeltaM<P> {
    /// The default target, equal masses `(1, 1, 1)/3`, at the parameter type.
    #[inline]
    pub fn equal_masses() -> [P; 3] {
        let one = P::one();
        [one / (one + one + one); 3]
    }
}

impl<P: Copy> BurrauThetaDeltaM<P> {
    /// `θ(u) = θ_min + (θ_max − θ_min)·u`.
    #[inline]
    pub fn theta<F: Float + From<P>>(&self, u: F) -> F {
        theta_at(self.theta_range, u)
    }

    /// `ν(θ(u))`.
    #[inline]
    pub fn nu<F: Float + Real + From<P>>(&self, u: F) -> F {
        nu_of(self.theta(u))
    }

    /// `m(u, v) = (1 − v)·m_Burrau(ν(θ(u))) + v·m_target`, given the Burrau masses `burrau` of `ν(θ(u))`.
    #[inline]
    pub fn blend<F: Float + From<P>>(&self, burrau: [F; 3], v: F) -> [F; 3] {
        let wide = <F as From<P>>::from;
        let keep = F::one() - v;
        let t = self.m_target;
        [
            keep * burrau[0] + v * wide(t[0]),
            keep * burrau[1] + v * wide(t[1]),
            keep * burrau[2] + v * wide(t[2]),
        ]
    }

    /// The masses at `(u, v)`: [`BurrauThetaDeltaM::blend`] of the embed's at `ν(θ(u))`.
    #[inline]
    pub fn masses<F: Float + Real + From<P>>(&self, u: F, v: F) -> [F; 3] {
        self.blend(embed(self.nu(u)).m, v)
    }

    /// The convention the chart's Burrau masses are stated in: the normalised one (chart_reference §4.2).
    #[inline]
    pub fn convention(&self) -> Convention {
        CONVENTION
    }

    /// [`BurrauThetaDeltaM::convention`] in words.
    #[inline]
    pub fn convention_statement(&self) -> &'static str {
        CONVENTION_STATEMENT
    }

    /// The axes' metadata: `θ` writes the configuration and the masses, δm the masses; the momenta are the rest
    /// convention's, so the chart is 2-swept.
    #[inline]
    pub fn axes(&self) -> [AxisMeta; 2] {
        [theta_axis(), vertical_axis(false)]
    }

    /// The chart's `system_image`, [`theta_image`] of its range.
    #[inline]
    pub fn system_image(&self) -> SystemImage
    where
        f64: From<P>,
    {
        theta_image(self.theta_range.map(f64::from))
    }
}

impl<P: Copy> BurrauThetaDeltaM<P>
where
    f64: From<P>,
{
    /// The chart's label: its name, [`theta_image`] of its range, and its quotient.
    #[inline]
    pub fn label(&self) -> ChartLabel<'_> {
        theta_label(self.name(), self.theta_range)
    }
}

/// `system` with its triangle's Jacobi vectors under the masses `masses` (the module's note): `ρ = r₁ − r₀ = (a/c, 0)`,
/// unchanged, and `λ = r₂ − r₀₁ = (−(m₁/M₀₁)·a/c, b/c)`. Only `λ` depends on the masses, through `r₀₁`.
#[inline]
pub fn jacobi<R: Float>(system: &System<R>, masses: &Masses<R>) -> System<R> {
    let w = masses.m[1] / masses.m01;
    System {
        lambda: [-(w * system.rho[0]), system.lambda[1]],
        ..*system
    }
}

/// The δm strip's decoder: the blended masses through the shared entry for a chart that sets masses, the triangle's
/// configuration under them through the shared canonical-frame entry, every momentum 0, and the shared descriptor. No
/// block reads its `z` slice.
pub struct DeltaMBlocks<R> {
    /// The system the embed gave: its triangle.
    system: System<R>,
    /// The blended masses.
    m: [R; 3],
}

impl<R> DeltaMBlocks<R> {
    /// The decoder of `system`'s triangle with the masses `m`, at rest.
    #[inline]
    pub fn new(system: System<R>, m: [R; 3]) -> Self {
        DeltaMBlocks { system, m }
    }
}

impl<R: LinkReal + PayloadReal> Blocks<R> for DeltaMBlocks<R> {
    #[inline]
    fn mass(&mut self, _z_mass: [R; 2]) -> Masses<R> {
        system_masses(&System {
            m: self.m,
            ..self.system
        })
    }

    #[inline]
    fn config(&mut self, _z_cfg: [R; 2], masses: &Masses<R>) -> Config<R> {
        system_config(&jacobi(&self.system, masses), masses)
    }

    /// The rest start: every momentum 0.
    #[inline]
    fn momentum(
        &mut self,
        _z_mom: [R; 4],
        _masses: &Masses<R>,
        _config: &Config<R>,
    ) -> Momentum<R> {
        let zero = R::zero();
        Momentum {
            q: [zero; 4],
            p_rho: [zero; 2],
            p_lambda: [zero; 2],
            p: [[zero; 2]; 3],
        }
    }

    #[inline]
    fn invariants(&mut self, ic: &Ic<R>) -> ICDescriptorOf<R> {
        descriptor::describe(ic)
    }
}

impl<P: Copy> Chart for BurrauThetaDeltaM<P>
where
    f64: From<P>,
{
    type Param = P;

    /// The zero vector, unread (the module's note).
    #[inline]
    fn map<F: Float + From<P>>(&self, _u: F, _v: F) -> ChartOut<F> {
        unread()
    }

    fn name(&self) -> &str {
        "BurrauThetaDeltaM"
    }

    /// `true`: the Burrau masses follow `ν(θ(u))`, blended toward the target along `v`.
    fn requires_per_pixel_mass(&self) -> bool {
        true
    }

    /// [`decode_delta_m`].
    #[inline]
    fn decode<S, R>(&self, u: R, v: R) -> Decoded<R>
    where
        S: Selection,
        R: LinkReal + PayloadReal + From<P>,
    {
        decode_delta_m(self, u, v)
    }

    /// Layer 2's `θ ∈ (0, π/2)` and the blended masses' `mᵢ > 0`, then layer 3 on the f64 decode (the module's note).
    fn validate(&self, u: f64, v: f64) -> ValidationResult {
        if let Some(r) = reject_early(self.theta(u), u, v, Constraint::MassPositive) {
            return r;
        }
        if !self.masses(u, v).iter().all(|&m| m > 0.0) {
            return ValidationResult::Reject {
                failed: Constraint::MassPositive,
            };
        }
        match decoded_sanity(&decode_delta_m(self, u, v)) {
            Some(failed) => ValidationResult::Reject { failed },
            None => ValidationResult::Valid,
        }
    }
}

/// `D ∘ Φ_strip,δm` at `(u, v)`: the triangle at `ν(θ(u))` with the masses [`BurrauThetaDeltaM::masses`], at rest.
#[inline]
pub fn decode_delta_m<R, P>(chart: &BurrauThetaDeltaM<P>, u: R, v: R) -> Decoded<R>
where
    R: LinkReal + PayloadReal + From<P>,
    P: Copy,
{
    let system = embed(chart.nu(u));
    let mut blocks = DeltaMBlocks::new(system, chart.blend(system.m, v));
    decode::decode_with(&mut blocks, &unread().z)
}

impl<P: Copy> ChartDecode for BurrauThetaDeltaM<P>
where
    f64: From<P>,
{
    /// The chart's own [`Chart::decode`], [`decode_delta_m`].
    #[inline]
    fn decode_at<S, R>(&self, u: R, v: R) -> Decoded<R>
    where
        S: Selection,
        R: LinkReal + PayloadReal + WarpReal + From<P>,
    {
        Chart::decode::<S, R>(self, u, v)
    }
}
