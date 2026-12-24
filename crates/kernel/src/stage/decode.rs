//! The decode stage (dd_decoder §2; chart_decoder_contract Part 2, Design axioms 3 and 4; core_design seams 2, 3 and
//! 5): per sample, `(u, v) → Φ → D → (m, r, p)`, in the kernel, monomorphised per chart and link set, and the
//! `ICDescriptor` written post-decode and pre-integration.
//!
//! **Monomorphised, never interpreted** (lowering Part 3, "Compute side"). [`sample`] is
//! generic over the chart `C` and the link selection `S`: each `(C, S)` is its own compiled variant, a
//! [`DecodeVariant`], whose compute entry point is a concrete `#[spirv(compute)]` wrapper ([`latent_defaults`],
//! [`latent_stick_breaking`], [`invariant_le_defaults`], [`invariant_lk_defaults`], and the charts whose masses vary per
//! pixel, [`mass_simplex_defaults`], [`burrau_defaults`], [`euclid_plane_defaults`] and [`mixed_mu1_alpha_defaults`],
//! the virial pair, [`mixed_alpha_virial_defaults`],
//! the acute Burrau strips, [`burrau_theta_k_defaults`], [`burrau_theta_lz_defaults`] and
//! [`burrau_theta_delta_m_defaults`], the shape sphere, [`shape_sphere_defaults`], and region D's third-body plane,
//! [`third_body_defaults`]) calling [`entry`]. Nothing at run
//! time names a chart, a chart id or an axis kind: adding a chart is a `Φ` ([`crate::chart`]), its decode
//! ([`ChartDecode`]), its [`UniformChart`] layout and one wrapper.
//!
//! **Uniforms, not code** (lowering Part 3; chart_decoder_contract Design axiom 6). The chart's parameters, `z₀`, `q₁`
//! and `q₂` for the latent chart, the slice values among `z₀`'s components, are the dispatch's uniform
//! ([`DecodeUniforms::chart`], [`UniformChart`]), so a navigation edit writes the uniform and recompiles nothing.
//!
//! **`η_E`** ([`DecodeUniforms::energy`], [`energy`], [`target`]; dd_decoder §3.7; lowering Part 3): the energy
//! target `E*` is a chart parameter, an invariant target, so a uniform, never a baked variant, and its explicit off
//! switch is a uniform flag beside it: the energy row's `x`, bit 0, on (1) or off (0), and its `y`, `E*`'s f32 bits.
//! Off is the `None` of [`sample_with`]'s `Option`, and `Some(0)` is a real target. The rescale runs through the
//! shared [`energy_norm`] after the chart's own decode, between the momentum block and the derived invariants, on a chart
//! that allows it; on one that forbids it ([`crate::chart::Chart::forbids_energy_normalisation`]) the target is read as
//! `None`, as chart-aware validation refuses such a view before anything decodes. The decode-only dispatch
//! (`engine::decode_dispatch::DecodeStage::run_with`) and its CPU counterpart (`decode_only_with`) take the same
//! `Option`.
//!
//! **`DECODE_MODE`** ([`DecodeUniforms::flags`], [`decode_mode`]): bit 0 of the quad's flags word, full (0) or
//! linearised (1) (scheduler_contract Part 5, `QuadRequest.flags`; deep_zoom §2). It is read from the uniform, so the
//! branch on it is uniform over the dispatch, and the dispatch is one quad's: a per-quad, workgroup-uniform flag, not a
//! runtime axis-kind interpreter (lowering Part 3's note). Only the full path exists here; the linearised path, `x₀ +
//! J_D·δ`, is not built: a linearised quad writes nothing and the host refuses to dispatch
//! one (`engine::decode_dispatch`).
//!
//! **The seam** (seam 3). [`DecodeOut::ic`], the canonical `(m, r, p)` ([`Ic`]), is the stage's only output
//! to the integrator side, written to a buffer of its own that holds `(m, r, p)` and nothing else ([`write_ic`]): no
//! chart, chart id or chart parameter is in it. The descriptor and the `DEGENERATE` tag go to the payload side's buffers
//! ([`write_descriptor`], [`tag`]).
//!
//! **Domain** (pitfalls §10): the stage is stateless; what its tests and the `decode-f32-eps` gate measure holds for
//! the decode alone, its inputs fixed, and says nothing about a trajectory.

use core::mem::offset_of;

use spirv_std::glam::{UVec3, UVec4, Vec4};
use spirv_std::spirv;

use crate::chart::energy::Mapping;
use crate::chart::invariant::{Invariant, WarpReal};
use crate::chart::mixed::{Alpha, ZMu1};
use crate::chart::physical::{AxisVirial, MixedEnergy};
use crate::chart::warp::{AxisWarp, WarpKind};
use crate::chart::{
    Burrau, BurrauLattice, BurrauThetaDeltaM, BurrauThetaK, BurrauThetaLz, Chart, ChartDecode,
    EuclidPlane, InvariantLE, InvariantLK, JacobiAc, Latent, MassSimplex, Mixed, ShapeMap,
    ShapeSphere, SideRatio, SuvakovPlane, ThirdBody,
};
use crate::decode::{descriptor, energy_norm, Degenerate, Ic};
use crate::generated::links::{
    tanh_sat, Defaults, LinkReal, PeriodicBeta, Select, Selection, SigmoidAlpha, SigmoidQ,
    StickBreaking,
};
use crate::payload::{ICDescriptor, ICDescriptorOf, PayloadReal};

/// The decode stage's per-dispatch uniform: the chart's parameters, the quad's flags word and the energy target.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct DecodeUniforms {
    /// The chart's parameters, 24 floats in six 16-byte rows, laid out by the chart's [`UniformChart`].
    pub chart: [Vec4; 6],
    /// `x`: the quad's flags word, bit 0 `DECODE_MODE` ([`decode_mode`]); `y`, `z`, `w`: zero, padding to 16 bytes.
    pub flags: UVec4,
    /// The holds' targets ([`energy`], [`target`], [`hold`], [`lz_target`]): `x` bit 0 the `E` switch and bit 1 the `L_z`
    /// switch, 1 on and 0 off; `y` the bits of the f32 `E*`, read only where bit 0 is on; `z` the bits of `L*`,
    /// read only where bit 1 is on; `w`: zero, padding to 16 bytes. With `L_z` off the row is `η_E`'s, byte for byte.
    pub energy: UVec4,
}

/// The energy row of the target `e_star`: `(1, E*'s bits, 0, 0)` for `Some(E*)`, `(0, 0, 0, 0)` for `None`, off.
#[inline]
pub fn energy(e_star: Option<f32>) -> UVec4 {
    match e_star {
        Some(e) => UVec4::new(1, e.to_bits(), 0, 0),
        None => UVec4::ZERO,
    }
}

/// The holds' row for the targets `e_star` and `lz_star`: [`energy`]'s, with bit 1 of `x` and `z` set from `lz_star`
/// where it is `Some`. Both `None` is the zero row.
#[inline]
pub fn hold(e_star: Option<f32>, lz_star: Option<f32>) -> UVec4 {
    let row = energy(e_star);
    match lz_star {
        Some(l) => UVec4::new(row.x | 2, row.y, l.to_bits(), 0),
        None => row,
    }
}

/// The `L_z` target the energy row `row` holds: `Some(L*)` where bit 1 of `x` is on, `None` where it is off.
#[inline]
pub fn lz_target(row: UVec4) -> Option<f32> {
    if row.x & 2 == 2 {
        Some(f32::from_bits(row.z))
    } else {
        None
    }
}

/// The target the energy row `row` holds: `Some(E*)` where the switch, `x`'s bit 0, is on, `None` where it is off.
#[inline]
pub fn target(row: UVec4) -> Option<f32> {
    if row.x & 1 == 1 {
        Some(f32::from_bits(row.y))
    } else {
        None
    }
}

/// The decoder a quad runs (scheduler_contract Part 5, `QuadRequest.flags` bit 0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeMode {
    /// The full nonlinear decode, `D ∘ Φ` (0).
    Full,
    /// The linearised decode `x₀ + J_D·δ` (1), deep_zoom §2; not built (the module's note).
    Linearised,
}

/// The decoder `flags` selects: bit 0, `DECODE_MODE`, 0 full and 1 linearised (scheduler_contract Part 5).
#[inline]
pub fn decode_mode(flags: u32) -> DecodeMode {
    if flags & 1 == 0 {
        DecodeMode::Full
    } else {
        DecodeMode::Linearised
    }
}

/// The flags word with `DECODE_MODE` set to `mode` and no other bit.
#[inline]
pub fn flags(mode: DecodeMode) -> u32 {
    match mode {
        DecodeMode::Full => 0,
        DecodeMode::Linearised => 1,
    }
}

/// A chart whose parameters the decode stage reads from its uniform ([`DecodeUniforms::chart`]), held at f32
/// (chart_reference §5.1: the kernel's uniform holds them at f32), and which it decodes by its own [`ChartDecode`].
pub trait UniformChart: Chart<Param = f32> + ChartDecode + Sized {
    /// The chart whose parameters are `rows`.
    fn from_uniform(rows: &[Vec4; 6]) -> Self;
    /// The chart's parameters as the uniform's rows; [`UniformChart::from_uniform`] reads them back.
    fn uniform(&self) -> [Vec4; 6];
}

/// `[a.x, a.y, a.z, a.w, b.x, b.y, b.z, b.w]`.
#[inline]
fn eight(a: Vec4, b: Vec4) -> [f32; 8] {
    [a.x, a.y, a.z, a.w, b.x, b.y, b.z, b.w]
}

/// `v[0..4]` and `v[4..8]` as two rows.
#[inline]
fn rows(v: &[f32; 8]) -> [Vec4; 2] {
    [
        Vec4::new(v[0], v[1], v[2], v[3]),
        Vec4::new(v[4], v[5], v[6], v[7]),
    ]
}

/// The latent chart's uniform: rows 0–1 `z₀`, rows 2–3 `q₁`, rows 4–5 `q₂`, each in the decoder's block layout.
impl UniformChart for Latent<f32> {
    #[inline]
    fn from_uniform(r: &[Vec4; 6]) -> Self {
        Latent {
            z0: eight(r[0], r[1]),
            q1: eight(r[2], r[3]),
            q2: eight(r[4], r[5]),
        }
    }

    #[inline]
    fn uniform(&self) -> [Vec4; 6] {
        let [a, b] = rows(&self.z0);
        let [c, d] = rows(&self.q1);
        let [e, f] = rows(&self.q2);
        [a, b, c, d, e, f]
    }
}

/// An invariant chart's uniform: row 0 `(z_α, z_β, z_μ₁, z_μ₂)`, row 1 `(K_max, γ_K, 0, 0)`, rows 2–5 zero.
#[inline]
fn invariant_rows(c: &Invariant<f32>) -> [Vec4; 6] {
    let zero = Vec4::ZERO;
    [
        Vec4::new(c.z_cfg[0], c.z_cfg[1], c.z_mass[0], c.z_mass[1]),
        Vec4::new(c.k_max, c.gamma_k, 0.0, 0.0),
        zero,
        zero,
        zero,
        zero,
    ]
}

/// The invariant chart whose uniform is `r`, as [`invariant_rows`] lays it out.
#[inline]
fn invariant_of(r: &[Vec4; 6]) -> Invariant<f32> {
    Invariant {
        z_cfg: [r[0].x, r[0].y],
        z_mass: [r[0].z, r[0].w],
        k_max: r[1].x,
        gamma_k: r[1].y,
    }
}

/// The `(L_z, E)` chart's uniform: row 0 `(z_α, z_β, z_μ₁, z_μ₂)`, row 1 `(K_max, γ_K, 0, 0)`, rows 2–5 zero.
impl UniformChart for InvariantLE<f32> {
    #[inline]
    fn from_uniform(r: &[Vec4; 6]) -> Self {
        InvariantLE(invariant_of(r))
    }

    #[inline]
    fn uniform(&self) -> [Vec4; 6] {
        invariant_rows(&self.0)
    }
}

/// The `(L_z, K)` chart's uniform, laid out as the `(L_z, E)` chart's.
impl UniformChart for InvariantLK<f32> {
    #[inline]
    fn from_uniform(r: &[Vec4; 6]) -> Self {
        InvariantLK(invariant_of(r))
    }

    #[inline]
    fn uniform(&self) -> [Vec4; 6] {
        invariant_rows(&self.0)
    }
}

/// The ternary mass plot's uniform: row 0 `(ν₀, ε_m, 0, 0)`, rows 1–5 zero.
impl UniformChart for MassSimplex<f32> {
    #[inline]
    fn from_uniform(r: &[Vec4; 6]) -> Self {
        MassSimplex {
            nu0: r[0].x,
            eps_m: r[0].y,
        }
    }

    #[inline]
    fn uniform(&self) -> [Vec4; 6] {
        let zero = Vec4::ZERO;
        [
            Vec4::new(self.nu0, self.eps_m, 0.0, 0.0),
            zero,
            zero,
            zero,
            zero,
            zero,
        ]
    }
}

/// The `(ν, K)` chart's uniform: row 0 `(ν_min, ν_max, K_max, γ_K)`, rows 1–5 zero.
impl UniformChart for Burrau<f32> {
    #[inline]
    fn from_uniform(r: &[Vec4; 6]) -> Self {
        Burrau {
            nu_range: [r[0].x, r[0].y],
            k_max: r[0].z,
            gamma_k: r[0].w,
        }
    }

    #[inline]
    fn uniform(&self) -> [Vec4; 6] {
        let zero = Vec4::ZERO;
        [
            Vec4::new(self.nu_range[0], self.nu_range[1], self.k_max, self.gamma_k),
            zero,
            zero,
            zero,
            zero,
            zero,
        ]
    }
}

/// The Euclid plane's uniform: row 0 `(m_min, m_max, ν_min, ν_max)`, rows 1–5 zero.
impl UniformChart for EuclidPlane<f32> {
    #[inline]
    fn from_uniform(r: &[Vec4; 6]) -> Self {
        EuclidPlane {
            m_range: [r[0].x, r[0].y],
            nu_range: [r[0].z, r[0].w],
        }
    }

    #[inline]
    fn uniform(&self) -> [Vec4; 6] {
        let zero = Vec4::ZERO;
        [
            Vec4::new(
                self.m_range[0],
                self.m_range[1],
                self.nu_range[0],
                self.nu_range[1],
            ),
            zero,
            zero,
            zero,
            zero,
            zero,
        ]
    }
}

/// The mixed chart `(z_μ1, α)`'s uniform: rows 0–1 the frozen controls, row 2 `(h_lo, h_hi, v_lo, v_hi)`, row 3 the
/// warps `(h_word, h_γ, v_word, v_γ)`, each word [`WarpKind`]'s index, 0 linear, so a zeroed row is today's chart; rows
/// 4–5 zero.
impl UniformChart for Mixed<ZMu1, Alpha, f32> {
    #[inline]
    fn from_uniform(r: &[Vec4; 6]) -> Self {
        let warp = |word: f32, gamma: f32| AxisWarp {
            kind: WarpKind::from_word(word as u32),
            gamma,
        };
        let mut chart = Mixed::new(eight(r[0], r[1]), [r[2].x, r[2].y], [r[2].z, r[2].w]);
        chart.warps = [warp(r[3].x, r[3].y), warp(r[3].z, r[3].w)];
        chart
    }

    #[inline]
    fn uniform(&self) -> [Vec4; 6] {
        let [a, b] = rows(&self.frozen);
        let zero = Vec4::ZERO;
        let ranges = Vec4::new(
            self.h_range[0],
            self.h_range[1],
            self.v_range[0],
            self.v_range[1],
        );
        let [h, v] = self.warps;
        let warps = Vec4::new(h.kind as u32 as f32, h.gamma, v.kind as u32 as f32, v.gamma);
        [a, b, ranges, warps, zero, zero]
    }
}

/// The virial pair `(α, Q)`'s uniform: rows 0–1 the frozen controls, row 2 `(α_lo, α_hi, Q_hi, Q_lo)`, row 3
/// `(γ_K, held L_z, mapping, 0)`, the mapping's word 0 warped and any other linear, rows 4–5 zero.
impl UniformChart for MixedEnergy<Alpha, AxisVirial, Defaults, f32> {
    #[inline]
    fn from_uniform(r: &[Vec4; 6]) -> Self {
        let mapping = if r[3].z == 0.0 {
            Mapping::Warped
        } else {
            Mapping::Linear
        };
        let mut c = MixedEnergy::new(
            eight(r[0], r[1]),
            [r[2].x, r[2].y],
            r[2].z,
            r[3].x,
            r[3].y,
            mapping,
        );
        c.bottom = r[2].w;
        c
    }

    #[inline]
    fn uniform(&self) -> [Vec4; 6] {
        let [a, b] = rows(&self.frozen);
        let zero = Vec4::ZERO;
        let mapping = match self.mapping {
            Mapping::Warped => 0.0,
            Mapping::Linear => 1.0,
        };
        [
            a,
            b,
            Vec4::new(self.a_range[0], self.a_range[1], self.top, self.bottom),
            Vec4::new(self.gamma_k, self.held, mapping, 0.0),
            zero,
            zero,
        ]
    }
}

/// A row of the acute Burrau strips' uniforms: `(θ_min, θ_max, a, b)`, the rest zero.
#[inline]
fn strip_rows(theta: [f32; 2], a: f32, b: f32) -> [Vec4; 6] {
    let zero = Vec4::ZERO;
    [
        Vec4::new(theta[0], theta[1], a, b),
        zero,
        zero,
        zero,
        zero,
        zero,
    ]
}

/// The `(θ, K)` strip's uniform: row 0 `(θ_min, θ_max, K_max, γ_K)`, rows 1–5 zero.
impl UniformChart for BurrauThetaK<f32> {
    #[inline]
    fn from_uniform(r: &[Vec4; 6]) -> Self {
        BurrauThetaK {
            theta_range: [r[0].x, r[0].y],
            k_max: r[0].z,
            gamma_k: r[0].w,
        }
    }

    #[inline]
    fn uniform(&self) -> [Vec4; 6] {
        strip_rows(self.theta_range, self.k_max, self.gamma_k)
    }
}

/// The `(θ, L_z)` strip's uniform: row 0 `(θ_min, θ_max, K, L_z fraction)`, rows 1–5 zero.
impl UniformChart for BurrauThetaLz<f32> {
    #[inline]
    fn from_uniform(r: &[Vec4; 6]) -> Self {
        BurrauThetaLz {
            theta_range: [r[0].x, r[0].y],
            k: r[0].z,
            lz_fraction: r[0].w,
        }
    }

    #[inline]
    fn uniform(&self) -> [Vec4; 6] {
        strip_rows(self.theta_range, self.k, self.lz_fraction)
    }
}

/// The `(θ, Δm)` strip's uniform: row 0 `(θ_min, θ_max, 0, 0)`, row 1 `(m₀*, m₁*, m₂*, 0)`, rows 2–5 zero.
impl UniformChart for BurrauThetaDeltaM<f32> {
    #[inline]
    fn from_uniform(r: &[Vec4; 6]) -> Self {
        BurrauThetaDeltaM {
            theta_range: [r[0].x, r[0].y],
            m_target: [r[1].x, r[1].y, r[1].z],
        }
    }

    #[inline]
    fn uniform(&self) -> [Vec4; 6] {
        let mut rows = strip_rows(self.theta_range, 0.0, 0.0);
        let m = self.m_target;
        rows[1] = Vec4::new(m[0], m[1], m[2], 0.0);
        rows
    }
}

/// The shape sphere's map as its uniform's word: 0 the spherical map, 1 the exponential.
#[inline]
fn map_word(map: ShapeMap) -> f32 {
    match map {
        ShapeMap::Spherical => 0.0,
        ShapeMap::Exponential => 1.0,
    }
}

/// The shape sphere's uniform: rows 0–2 `(n₀, s)`, `(e₁, I)` and `(e₂, φ_f)`, row 3 `z₀`'s momentum block, row 4
/// `(z_μ1, z_μ2, map, 0)`, the map's word 0 spherical and any other exponential (`map_word`), row 5 zero. The map is a
/// chart parameter (chart_reference §3.3, "state which is used"), so a uniform, as `DECODE_MODE` is, its branch uniform
/// over the dispatch and taken before the decode.
impl UniformChart for ShapeSphere<f32> {
    #[inline]
    fn from_uniform(r: &[Vec4; 6]) -> Self {
        let three = |v: Vec4| [v.x, v.y, v.z];
        ShapeSphere {
            map: if r[4].z == 0.0 {
                ShapeMap::Spherical
            } else {
                ShapeMap::Exponential
            },
            n0: three(r[0]),
            e1: three(r[1]),
            e2: three(r[2]),
            scale: r[0].w,
            inertia: r[1].w,
            phase: r[2].w,
            z_mom: [r[3].x, r[3].y, r[3].z, r[3].w],
            z_mass: [r[4].x, r[4].y],
        }
    }

    #[inline]
    fn uniform(&self) -> [Vec4; 6] {
        let row = |v: [f32; 3], w: f32| Vec4::new(v[0], v[1], v[2], w);
        [
            row(self.n0, self.scale),
            row(self.e1, self.inertia),
            row(self.e2, self.phase),
            Vec4::new(self.z_mom[0], self.z_mom[1], self.z_mom[2], self.z_mom[3]),
            Vec4::new(self.z_mass[0], self.z_mass[1], map_word(self.map), 0.0),
            Vec4::ZERO,
        ]
    }
}

/// The Burrau lattice's uniform: row 0 `(M, 0, 0, 0)`, rows 1–5 zero.
impl UniformChart for BurrauLattice<f32> {
    #[inline]
    fn from_uniform(r: &[Vec4; 6]) -> Self {
        BurrauLattice { m_max: r[0].x }
    }

    #[inline]
    fn uniform(&self) -> [Vec4; 6] {
        let zero = Vec4::ZERO;
        [
            Vec4::new(self.m_max, 0.0, 0.0, 0.0),
            zero,
            zero,
            zero,
            zero,
            zero,
        ]
    }
}

/// The third-body plane's uniform: row 0 `(m₀, m₁, m₂, 0)`, row 1 `q̄`, row 2 the window `(centre, half)`, rows 3–5
/// zero. No region-D mask is among them: every pixel of the window decodes, the signed half included.
impl UniformChart for ThirdBody<f32> {
    #[inline]
    fn from_uniform(r: &[Vec4; 6]) -> Self {
        ThirdBody {
            m: [r[0].x, r[0].y, r[0].z],
            q: [r[1].x, r[1].y, r[1].z, r[1].w],
            centre: [r[2].x, r[2].y],
            half: [r[2].z, r[2].w],
        }
    }

    #[inline]
    fn uniform(&self) -> [Vec4; 6] {
        [
            Vec4::new(self.m[0], self.m[1], self.m[2], 0.0),
            Vec4::new(self.q[0], self.q[1], self.q[2], self.q[3]),
            Vec4::new(self.centre[0], self.centre[1], self.half[0], self.half[1]),
            Vec4::ZERO,
            Vec4::ZERO,
            Vec4::ZERO,
        ]
    }
}

/// The Šuvakov plane's uniform: row 0 `(m₃, 0, 0, 0)`, row 1 the window `(centre, half)`, rows 2–5 zero.
impl UniformChart for SuvakovPlane<f32> {
    #[inline]
    fn from_uniform(r: &[Vec4; 6]) -> Self {
        SuvakovPlane {
            m3: r[0].x,
            centre: [r[1].x, r[1].y],
            half: [r[1].z, r[1].w],
        }
    }

    #[inline]
    fn uniform(&self) -> [Vec4; 6] {
        let zero = Vec4::ZERO;
        [
            Vec4::new(self.m3, 0.0, 0.0, 0.0),
            Vec4::new(self.centre[0], self.centre[1], self.half[0], self.half[1]),
            zero,
            zero,
            zero,
            zero,
        ]
    }
}

/// The side-ratio plane's uniform: row 0 `(m₀, m₁, m₂, 0)`, row 1 the window `(centre, half)`, rows 2–5 zero.
impl UniformChart for SideRatio<f32> {
    #[inline]
    fn from_uniform(r: &[Vec4; 6]) -> Self {
        SideRatio {
            m: [r[0].x, r[0].y, r[0].z],
            centre: [r[1].x, r[1].y],
            half: [r[1].z, r[1].w],
        }
    }

    #[inline]
    fn uniform(&self) -> [Vec4; 6] {
        let zero = Vec4::ZERO;
        [
            Vec4::new(self.m[0], self.m[1], self.m[2], 0.0),
            Vec4::new(self.centre[0], self.centre[1], self.half[0], self.half[1]),
            zero,
            zero,
            zero,
            zero,
        ]
    }
}

/// The collinear-perpendicular Jacobi plane's uniform: row 0 `(L, 0, 0, 0)`, row 2 the window `(centre, half)` over
/// `(a, c)`, the other rows zero.
impl UniformChart for JacobiAc<f32> {
    #[inline]
    fn from_uniform(r: &[Vec4; 6]) -> Self {
        JacobiAc {
            l: r[0].x,
            centre: [r[2].x, r[2].y],
            half: [r[2].z, r[2].w],
        }
    }

    #[inline]
    fn uniform(&self) -> [Vec4; 6] {
        [
            Vec4::new(self.l, 0.0, 0.0, 0.0),
            Vec4::ZERO,
            Vec4::new(self.centre[0], self.centre[1], self.half[0], self.half[1]),
            Vec4::ZERO,
            Vec4::ZERO,
            Vec4::ZERO,
        ]
    }
}

/// One chart and link set the kernel is built for: the chart, the selection, and the name of its compute entry point
/// in the WGSL, as naga names it from the wrapper's module path.
pub trait DecodeVariant {
    /// The chart, a type parameter of the stage.
    type Chart: UniformChart;
    /// The link selection, a type parameter of the stage.
    type Links: Selection;
    /// The compute entry point's name.
    const ENTRY: &'static str;
}

/// The latent chart under the default links ([`Defaults`]).
pub struct LatentDefaults;

impl DecodeVariant for LatentDefaults {
    type Chart = Latent<f32>;
    type Links = Defaults;
    const ENTRY: &'static str = "stage_decode_latent_defaults";
}

/// The default links with `stick_breaking` the mass link: the selection whose saturated corner reaches
/// `DEGENERATE(M01_TINY)` (dd_decoder §3.1; `crate::decode::mass`).
pub type StickBreakingLinks =
    Select<StickBreaking, SigmoidAlpha, PeriodicBeta, SigmoidQ, SigmoidQ, SigmoidQ, SigmoidQ>;

/// The latent chart under [`StickBreakingLinks`].
pub struct LatentStickBreaking;

impl DecodeVariant for LatentStickBreaking {
    type Chart = Latent<f32>;
    type Links = StickBreakingLinks;
    const ENTRY: &'static str = "stage_decode_latent_stick_breaking";
}

/// The `(L_z, E)` chart under the default links.
pub struct InvariantLEDefaults;

impl DecodeVariant for InvariantLEDefaults {
    type Chart = InvariantLE<f32>;
    type Links = Defaults;
    const ENTRY: &'static str = "stage_decode_invariant_le_defaults";
}

/// The `(L_z, K)` chart under the default links.
pub struct InvariantLKDefaults;

impl DecodeVariant for InvariantLKDefaults {
    type Chart = InvariantLK<f32>;
    type Links = Defaults;
    const ENTRY: &'static str = "stage_decode_invariant_lk_defaults";
}

/// The ternary mass plot under the default links, which it does not read: its masses are its own.
pub struct MassSimplexDefaults;

impl DecodeVariant for MassSimplexDefaults {
    type Chart = MassSimplex<f32>;
    type Links = Defaults;
    const ENTRY: &'static str = "stage_decode_mass_simplex_defaults";
}

/// The `(ν, K)` chart under the default links, which it does not read.
pub struct BurrauDefaults;

impl DecodeVariant for BurrauDefaults {
    type Chart = Burrau<f32>;
    type Links = Defaults;
    const ENTRY: &'static str = "stage_decode_burrau_defaults";
}

/// The Euclid plane under the default links, which it does not read.
pub struct EuclidPlaneDefaults;

impl DecodeVariant for EuclidPlaneDefaults {
    type Chart = EuclidPlane<f32>;
    type Links = Defaults;
    const ENTRY: &'static str = "stage_decode_euclid_plane_defaults";
}

/// The mixed chart `(z_μ1, α)`, a mass axis and a derived configuration axis, under the default links.
pub struct MixedMu1AlphaDefaults;

impl DecodeVariant for MixedMu1AlphaDefaults {
    type Chart = Mixed<ZMu1, Alpha, f32>;
    type Links = Defaults;
    const ENTRY: &'static str = "stage_decode_mixed_mu1_alpha_defaults";
}

/// The virial pair `(α, Q)`, a derived configuration axis and the virial ratio, under the default links.
pub struct MixedAlphaVirialDefaults;

impl DecodeVariant for MixedAlphaVirialDefaults {
    type Chart = MixedEnergy<Alpha, AxisVirial, Defaults, f32>;
    type Links = Defaults;
    const ENTRY: &'static str = "stage_decode_mixed_alpha_virial_defaults";
}

/// The `(θ, K)` strip under the default links, which it does not read.
pub struct BurrauThetaKDefaults;

impl DecodeVariant for BurrauThetaKDefaults {
    type Chart = BurrauThetaK<f32>;
    type Links = Defaults;
    const ENTRY: &'static str = "stage_decode_burrau_theta_k_defaults";
}

/// The `(θ, L_z)` strip under the default links, which it does not read.
pub struct BurrauThetaLzDefaults;

impl DecodeVariant for BurrauThetaLzDefaults {
    type Chart = BurrauThetaLz<f32>;
    type Links = Defaults;
    const ENTRY: &'static str = "stage_decode_burrau_theta_lz_defaults";
}

/// The `(θ, Δm)` strip under the default links, which it does not read.
pub struct BurrauThetaDeltaMDefaults;

impl DecodeVariant for BurrauThetaDeltaMDefaults {
    type Chart = BurrauThetaDeltaM<f32>;
    type Links = Defaults;
    const ENTRY: &'static str = "stage_decode_burrau_theta_delta_m_defaults";
}

/// The shape sphere under the default links, which decode its held mass and momentum blocks.
pub struct ShapeSphereDefaults;

impl DecodeVariant for ShapeSphereDefaults {
    type Chart = ShapeSphere<f32>;
    type Links = Defaults;
    const ENTRY: &'static str = "stage_decode_shape_sphere_defaults";
}

/// The third-body plane `(ξ, η)` under the default links, which it does not read: region D's pair.
pub struct ThirdBodyDefaults;

impl DecodeVariant for ThirdBodyDefaults {
    type Chart = ThirdBody<f32>;
    type Links = Defaults;
    const ENTRY: &'static str = "stage_decode_third_body_defaults";
}

/// The Šuvakov plane under the default links, which it does not read.
pub struct SuvakovPlaneDefaults;

impl DecodeVariant for SuvakovPlaneDefaults {
    type Chart = SuvakovPlane<f32>;
    type Links = Defaults;
    const ENTRY: &'static str = "stage_decode_suvakov_plane_defaults";
}

/// The side-ratio plane at rest under the default links, which it does not read.
pub struct SideRatioDefaults;

impl DecodeVariant for SideRatioDefaults {
    type Chart = SideRatio<f32>;
    type Links = Defaults;
    const ENTRY: &'static str = "stage_decode_side_ratio_defaults";
}

/// The collinear-perpendicular Jacobi plane `(a, c; L)` under the default links, which it does not read.
pub struct JacobiAcDefaults;

impl DecodeVariant for JacobiAcDefaults {
    type Chart = JacobiAc<f32>;
    type Links = Defaults;
    const ENTRY: &'static str = "stage_decode_jacobi_ac_defaults";
}

/// The Burrau integer lattice under the default links, which it does not read: both axes quantised to cells.
pub struct BurrauLatticeDefaults;

impl DecodeVariant for BurrauLatticeDefaults {
    type Chart = BurrauLattice<f32>;
    type Links = Defaults;
    const ENTRY: &'static str = "stage_decode_burrau_lattice_defaults";
}

/// One sample's decode: the integrator's input and the payload side's record of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DecodeOut<R: PayloadReal> {
    /// The canonical `(m, r, p)`: the only output that crosses to the integrator (seam 3).
    pub ic: Ic<R>,
    /// The `ICDescriptor`, written post-decode, pre-integration.
    pub descriptor: ICDescriptorOf<R>,
    /// `Some(reason)` for a `DEGENERATE` decode, kept, never dropped.
    pub degenerate: Option<Degenerate>,
}

/// The decode stage at `(u, v)` with `η_E` off: [`sample_with`] at `None`.
#[inline]
pub fn sample<C, S, R>(chart: &C, u: R, v: R) -> DecodeOut<R>
where
    C: ChartDecode,
    S: Selection,
    R: LinkReal + PayloadReal + WarpReal + From<C::Param>,
{
    sample_with::<C, S, R>(chart, u, v, None)
}

/// The decode stage at `(u, v)` toward the energy target `e_star`: `D ∘ Φ` through the shared decoder, the chart's own
/// ([`ChartDecode`]), then `η_E` through the shared [`energy_norm::apply_shared`] where the chart allows it (dd_decoder §3.7;
/// the module's note), under the chart `C` and the selection `S`, at the float type `R`: f32 in the kernel ([`entry`])
/// and f64 on the CPU (`engine::decode_dispatch::decode_only_with`), from this one source. `None` is off,
/// and leaves the chart's decode untouched, bit for bit.
#[inline]
pub fn sample_with<C, S, R>(chart: &C, u: R, v: R, e_star: Option<R>) -> DecodeOut<R>
where
    C: ChartDecode,
    S: Selection,
    R: LinkReal + PayloadReal + WarpReal + From<C::Param>,
{
    let (d, _) = energy_norm::apply_shared(
        chart.decode_at::<S, R>(u, v),
        e_star,
        chart.forbids_energy_normalisation(),
    );
    DecodeOut {
        ic: d.ic,
        descriptor: d.descriptor,
        degenerate: d.degenerate,
    }
}

/// [`sample_with`] with `L_z` held at `lz_star` too, where the chart leaves it free ([`Chart::lz_hold`]): the step is
/// [`hold::apply_shared`](crate::decode::hold::apply_shared), which is `η_E`'s result bit for bit wherever `lz_star` is
/// `None`.
#[inline]
pub fn sample_held<C, S, R>(
    chart: &C,
    u: R,
    v: R,
    e_star: Option<R>,
    lz_star: Option<R>,
) -> DecodeOut<R>
where
    C: ChartDecode,
    S: Selection,
    R: LinkReal + PayloadReal + WarpReal + From<C::Param>,
{
    let (d, _) = crate::decode::hold::apply_shared(
        chart.decode_at::<S, R>(u, v),
        e_star,
        chart.forbids_energy_normalisation(),
        lz_star,
        chart.lz_hold(),
    );
    DecodeOut {
        ic: d.ic,
        descriptor: d.descriptor,
        degenerate: d.degenerate,
    }
}

/// The words of one sample's `(m, r, p)` in the integrator's input buffer: `m₀ m₁ m₂`, then `r₀ r₁ r₂` and `p₀ p₁ p₂`,
/// each `x` then `y`.
#[inline]
pub fn ic_words() -> usize {
    core::mem::size_of::<Ic<f32>>() / 4
}

/// The words of one sample's `ICDescriptor`, the generated struct at f32 (64 B).
#[inline]
pub fn descriptor_words() -> usize {
    core::mem::size_of::<ICDescriptor>() / 4
}

/// The tag word of `degenerate`: 0 for none, 1 for `M01_TINY`, 2 for `ENERGY_INFEASIBLE`, 3 for `ENERGY_UNSCALABLE`, 4
/// for `INVARIANT_INFEASIBLE`, 5 for `NO_QUALIFYING_SEED`: one word for each member of the closed set
/// ([`crate::decode::degenerate::ALL`]). It is this dispatch's readback, not payload §2's `decode_failed` detail code,
/// which is [`Degenerate::detail`] (dd_decoder §2's map).
#[inline]
pub fn tag(degenerate: Option<Degenerate>) -> u32 {
    match degenerate {
        None => 0,
        Some(Degenerate::M01Tiny) => 1,
        Some(Degenerate::EnergyInfeasible) => 2,
        Some(Degenerate::EnergyUnscalable) => 3,
        Some(Degenerate::InvariantInfeasible) => 4,
        Some(Degenerate::NoQualifyingSeed) => 5,
    }
}

/// The `DEGENERATE` reason of a tag word, `Err` with the word for one [`tag`] never writes.
#[inline]
pub fn untag(word: u32) -> Result<Option<Degenerate>, u32> {
    match word {
        0 => Ok(None),
        1 => Ok(Some(Degenerate::M01Tiny)),
        2 => Ok(Some(Degenerate::EnergyInfeasible)),
        3 => Ok(Some(Degenerate::EnergyUnscalable)),
        4 => Ok(Some(Degenerate::InvariantInfeasible)),
        5 => Ok(Some(Degenerate::NoQualifyingSeed)),
        other => Err(other),
    }
}

/// Writes the f32 value `v` at word `at` of `out`.
#[inline]
fn put(out: &mut [u32], at: usize, v: f32) {
    out[at] = v.to_bits();
}

/// Writes `ic` as sample `i`'s words in `out`, the integrator's input buffer, in [`ic_words`]' order: constant offsets.
#[inline]
pub fn write_ic(out: &mut [u32], i: usize, ic: &Ic<f32>) {
    write_ic_at(out, i * ic_words(), ic);
}

/// Writes `ic`'s [`ic_words`] words in `out` from word `at`, in [`write_ic`]'s order.
#[inline]
pub fn write_ic_at(out: &mut [u32], at: usize, ic: &Ic<f32>) {
    put(out, at, ic.m[0]);
    put(out, at + 1, ic.m[1]);
    put(out, at + 2, ic.m[2]);
    put(out, at + 3, ic.r[0][0]);
    put(out, at + 4, ic.r[0][1]);
    put(out, at + 5, ic.r[1][0]);
    put(out, at + 6, ic.r[1][1]);
    put(out, at + 7, ic.r[2][0]);
    put(out, at + 8, ic.r[2][1]);
    put(out, at + 9, ic.p[0][0]);
    put(out, at + 10, ic.p[0][1]);
    put(out, at + 11, ic.p[1][0]);
    put(out, at + 12, ic.p[1][1]);
    put(out, at + 13, ic.p[2][0]);
    put(out, at + 14, ic.p[2][1]);
}

/// The f32 value at word `at` of `words`.
#[inline]
fn get(words: &[u32], at: usize) -> f32 {
    f32::from_bits(words[at])
}

/// Sample `i`'s `(m, r, p)` from the integrator's input buffer `words`, as [`write_ic`] wrote it. No closure holds the
/// slice, so the kernel's SPIR-V keeps no slice pointer in a struct, which naga refuses.
#[inline]
pub fn read_ic(words: &[u32], i: usize) -> Ic<f32> {
    read_ic_at(words, i * ic_words())
}

/// The `(m, r, p)` whose [`ic_words`] words start at word `at` of `words`, as [`write_ic_at`] wrote them.
#[inline]
pub fn read_ic_at(words: &[u32], at: usize) -> Ic<f32> {
    Ic {
        m: [get(words, at), get(words, at + 1), get(words, at + 2)],
        r: [
            [get(words, at + 3), get(words, at + 4)],
            [get(words, at + 5), get(words, at + 6)],
            [get(words, at + 7), get(words, at + 8)],
        ],
        p: [
            [get(words, at + 9), get(words, at + 10)],
            [get(words, at + 11), get(words, at + 12)],
            [get(words, at + 13), get(words, at + 14)],
        ],
    }
}

/// Writes `d` as sample `i`'s `ICDescriptor` in `out`, each member at its offset in the generated struct, the padding
/// as `d` holds it (zero).
#[inline]
pub fn write_descriptor(out: &mut [u32], i: usize, d: &ICDescriptor) {
    let base = i * descriptor_words();
    let at = |offset: usize| base + offset / 4;
    put(out, at(offset_of!(ICDescriptor, m0)), d.m0);
    put(out, at(offset_of!(ICDescriptor, m1)), d.m1);
    put(out, at(offset_of!(ICDescriptor, m2)), d.m2);
    put(out, at(offset_of!(ICDescriptor, q_mass)), d.q_mass);
    put(out, at(offset_of!(ICDescriptor, rho_mag)), d.rho_mag);
    put(out, at(offset_of!(ICDescriptor, lambda_mag)), d.lambda_mag);
    put(out, at(offset_of!(ICDescriptor, rho_ratio)), d.rho_ratio);
    put(out, at(offset_of!(ICDescriptor, rho_angle)), d.rho_angle);
    put(out, at(offset_of!(ICDescriptor, K_0)), d.K_0);
    put(out, at(offset_of!(ICDescriptor, V_0)), d.V_0);
    put(
        out,
        at(offset_of!(ICDescriptor, virial_ratio)),
        d.virial_ratio,
    );
    put(
        out,
        at(offset_of!(ICDescriptor, r_min_pair_0)),
        d.r_min_pair_0,
    );
    let pad = at(offset_of!(ICDescriptor, _pad));
    out[pad] = d._pad[0];
    out[pad + 1] = d._pad[1];
    out[pad + 2] = d._pad[2];
    out[pad + 3] = d._pad[3];
}

/// Sample `i`'s `ICDescriptor` from the descriptor buffer `words`, as [`write_descriptor`] wrote it.
#[inline]
pub fn read_descriptor(words: &[u32], i: usize) -> ICDescriptor {
    let base = i * descriptor_words();
    let at = |offset: usize| base + offset / 4;
    let pad = at(offset_of!(ICDescriptor, _pad));
    ICDescriptor {
        m0: get(words, at(offset_of!(ICDescriptor, m0))),
        m1: get(words, at(offset_of!(ICDescriptor, m1))),
        m2: get(words, at(offset_of!(ICDescriptor, m2))),
        q_mass: get(words, at(offset_of!(ICDescriptor, q_mass))),
        rho_mag: get(words, at(offset_of!(ICDescriptor, rho_mag))),
        lambda_mag: get(words, at(offset_of!(ICDescriptor, lambda_mag))),
        rho_ratio: get(words, at(offset_of!(ICDescriptor, rho_ratio))),
        rho_angle: get(words, at(offset_of!(ICDescriptor, rho_angle))),
        K_0: get(words, at(offset_of!(ICDescriptor, K_0))),
        V_0: get(words, at(offset_of!(ICDescriptor, V_0))),
        virial_ratio: get(words, at(offset_of!(ICDescriptor, virial_ratio))),
        r_min_pair_0: get(words, at(offset_of!(ICDescriptor, r_min_pair_0))),
        _pad: [words[pad], words[pad + 1], words[pad + 2], words[pad + 3]],
        _tail: Default::default(),
    }
}

/// The decode stage's body for the variant `V`, invocation `i`: under `DECODE_MODE` full, sample `i`'s `(u, v)`, the
/// pair `uv[2i], uv[2i + 1]`, decoded through `V`'s chart, its parameters read from `uniforms`, toward the energy target
/// the uniform's energy row holds ([`target`], [`sample_with`]), and its `(m, r, p)`, tag and descriptor written at
/// sample `i` of `ic`, `tags` and `descriptors`. Invocations past the last sample write
/// nothing, and so does a linearised quad, whose path is not built (the module's note).
#[inline]
pub fn entry<V: DecodeVariant>(
    i: u32,
    uniforms: &DecodeUniforms,
    uv: &[f32],
    ic: &mut [u32],
    tags: &mut [u32],
    descriptors: &mut [u32],
) {
    let i = i as usize;
    if i < uv.len() / 2 && decode_mode(uniforms.flags.x) == DecodeMode::Full {
        let chart = V::Chart::from_uniform(&uniforms.chart);
        let e_star = target(uniforms.energy);
        let lz_star = lz_target(uniforms.energy);
        let out = sample_held::<V::Chart, V::Links, f32>(
            &chart,
            uv[2 * i],
            uv[2 * i + 1],
            e_star,
            lz_star,
        );
        write_ic(ic, i, &out.ic);
        tags[i] = tag(out.degenerate);
        write_descriptor(descriptors, i, &out.descriptor);
    }
}

/// The kernel's own f32 sine and cosine on given arguments ([`crate::trig::sin_cos_f32`], which the decode's `cos α`
/// and every other f32 `sin` and `cos` call): invocation `i` reads `x` at word `i` of `x` and writes `sin x`, `cos x` at
/// words `2i`, `2i + 1` of `out`; an invocation past the last argument writes nothing.
#[cfg(any(not(target_arch = "spirv"), feature = "base"))]
#[spirv(compute(threads(64)))]
pub fn sine_cosine(
    #[spirv(global_invocation_id)] id: UVec3,
    #[spirv(storage_buffer, descriptor_set = 0, binding = 0)] x: &[u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 1)] out: &mut [u32],
) {
    let i = id.x as usize;
    if i < x.len() {
        let (s, c) = crate::trig::sin_cos_f32(f32::from_bits(x[i]));
        out[2 * i] = s.to_bits();
        out[2 * i + 1] = c.to_bits();
    }
}

/// The decode stage's compute entry point for [`LatentDefaults`], one invocation per sample, at the workgroup size of the
/// GPU harness (64).
#[cfg(any(not(target_arch = "spirv"), feature = "base"))]
#[spirv(compute(threads(64)))]
pub fn latent_defaults(
    #[spirv(global_invocation_id)] id: UVec3,
    #[spirv(uniform, descriptor_set = 0, binding = 0)] uniforms: &DecodeUniforms,
    #[spirv(storage_buffer, descriptor_set = 0, binding = 1)] uv: &[f32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 2)] ic: &mut [u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 3)] tags: &mut [u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 4)] descriptors: &mut [u32],
) {
    entry::<LatentDefaults>(id.x, uniforms, uv, ic, tags, descriptors);
}

/// The decode stage's compute entry point for [`LatentStickBreaking`], as [`latent_defaults`] is for the defaults.
#[cfg(any(not(target_arch = "spirv"), feature = "base"))]
#[spirv(compute(threads(64)))]
pub fn latent_stick_breaking(
    #[spirv(global_invocation_id)] id: UVec3,
    #[spirv(uniform, descriptor_set = 0, binding = 0)] uniforms: &DecodeUniforms,
    #[spirv(storage_buffer, descriptor_set = 0, binding = 1)] uv: &[f32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 2)] ic: &mut [u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 3)] tags: &mut [u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 4)] descriptors: &mut [u32],
) {
    entry::<LatentStickBreaking>(id.x, uniforms, uv, ic, tags, descriptors);
}

/// The decode stage's compute entry point for [`InvariantLEDefaults`], as [`latent_defaults`] is for the latent chart.
#[cfg(any(not(target_arch = "spirv"), feature = "base"))]
#[spirv(compute(threads(64)))]
pub fn invariant_le_defaults(
    #[spirv(global_invocation_id)] id: UVec3,
    #[spirv(uniform, descriptor_set = 0, binding = 0)] uniforms: &DecodeUniforms,
    #[spirv(storage_buffer, descriptor_set = 0, binding = 1)] uv: &[f32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 2)] ic: &mut [u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 3)] tags: &mut [u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 4)] descriptors: &mut [u32],
) {
    entry::<InvariantLEDefaults>(id.x, uniforms, uv, ic, tags, descriptors);
}

/// The decode stage's compute entry point for [`InvariantLKDefaults`], as [`latent_defaults`] is for the latent chart.
#[cfg(any(not(target_arch = "spirv"), feature = "base"))]
#[spirv(compute(threads(64)))]
pub fn invariant_lk_defaults(
    #[spirv(global_invocation_id)] id: UVec3,
    #[spirv(uniform, descriptor_set = 0, binding = 0)] uniforms: &DecodeUniforms,
    #[spirv(storage_buffer, descriptor_set = 0, binding = 1)] uv: &[f32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 2)] ic: &mut [u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 3)] tags: &mut [u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 4)] descriptors: &mut [u32],
) {
    entry::<InvariantLKDefaults>(id.x, uniforms, uv, ic, tags, descriptors);
}

/// The decode stage's compute entry point for [`MassSimplexDefaults`], as [`latent_defaults`] is for the latent chart.
#[cfg(any(not(target_arch = "spirv"), feature = "base"))]
#[spirv(compute(threads(64)))]
pub fn mass_simplex_defaults(
    #[spirv(global_invocation_id)] id: UVec3,
    #[spirv(uniform, descriptor_set = 0, binding = 0)] uniforms: &DecodeUniforms,
    #[spirv(storage_buffer, descriptor_set = 0, binding = 1)] uv: &[f32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 2)] ic: &mut [u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 3)] tags: &mut [u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 4)] descriptors: &mut [u32],
) {
    entry::<MassSimplexDefaults>(id.x, uniforms, uv, ic, tags, descriptors);
}

/// The decode stage's compute entry point for [`BurrauDefaults`], as [`latent_defaults`] is for the latent chart.
#[cfg(any(not(target_arch = "spirv"), feature = "base"))]
#[spirv(compute(threads(64)))]
pub fn burrau_defaults(
    #[spirv(global_invocation_id)] id: UVec3,
    #[spirv(uniform, descriptor_set = 0, binding = 0)] uniforms: &DecodeUniforms,
    #[spirv(storage_buffer, descriptor_set = 0, binding = 1)] uv: &[f32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 2)] ic: &mut [u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 3)] tags: &mut [u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 4)] descriptors: &mut [u32],
) {
    entry::<BurrauDefaults>(id.x, uniforms, uv, ic, tags, descriptors);
}

/// The decode stage's compute entry point for [`EuclidPlaneDefaults`], as [`latent_defaults`] is for the latent chart.
#[cfg(any(not(target_arch = "spirv"), feature = "base"))]
#[spirv(compute(threads(64)))]
pub fn euclid_plane_defaults(
    #[spirv(global_invocation_id)] id: UVec3,
    #[spirv(uniform, descriptor_set = 0, binding = 0)] uniforms: &DecodeUniforms,
    #[spirv(storage_buffer, descriptor_set = 0, binding = 1)] uv: &[f32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 2)] ic: &mut [u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 3)] tags: &mut [u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 4)] descriptors: &mut [u32],
) {
    entry::<EuclidPlaneDefaults>(id.x, uniforms, uv, ic, tags, descriptors);
}

/// The decode stage's compute entry point for [`MixedMu1AlphaDefaults`], as [`latent_defaults`] is for the latent chart.
#[cfg(any(not(target_arch = "spirv"), feature = "base"))]
#[spirv(compute(threads(64)))]
pub fn mixed_mu1_alpha_defaults(
    #[spirv(global_invocation_id)] id: UVec3,
    #[spirv(uniform, descriptor_set = 0, binding = 0)] uniforms: &DecodeUniforms,
    #[spirv(storage_buffer, descriptor_set = 0, binding = 1)] uv: &[f32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 2)] ic: &mut [u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 3)] tags: &mut [u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 4)] descriptors: &mut [u32],
) {
    entry::<MixedMu1AlphaDefaults>(id.x, uniforms, uv, ic, tags, descriptors);
}

/// The decode stage's compute entry point for [`MixedAlphaVirialDefaults`], as [`latent_defaults`] is for the latent
/// chart.
#[cfg(any(not(target_arch = "spirv"), feature = "base"))]
#[spirv(compute(threads(64)))]
pub fn mixed_alpha_virial_defaults(
    #[spirv(global_invocation_id)] id: UVec3,
    #[spirv(uniform, descriptor_set = 0, binding = 0)] uniforms: &DecodeUniforms,
    #[spirv(storage_buffer, descriptor_set = 0, binding = 1)] uv: &[f32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 2)] ic: &mut [u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 3)] tags: &mut [u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 4)] descriptors: &mut [u32],
) {
    entry::<MixedAlphaVirialDefaults>(id.x, uniforms, uv, ic, tags, descriptors);
}

/// The decode stage's compute entry point for [`BurrauThetaKDefaults`], as [`latent_defaults`] is for the latent chart.
#[cfg(any(not(target_arch = "spirv"), feature = "base"))]
#[spirv(compute(threads(64)))]
pub fn burrau_theta_k_defaults(
    #[spirv(global_invocation_id)] id: UVec3,
    #[spirv(uniform, descriptor_set = 0, binding = 0)] uniforms: &DecodeUniforms,
    #[spirv(storage_buffer, descriptor_set = 0, binding = 1)] uv: &[f32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 2)] ic: &mut [u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 3)] tags: &mut [u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 4)] descriptors: &mut [u32],
) {
    entry::<BurrauThetaKDefaults>(id.x, uniforms, uv, ic, tags, descriptors);
}

/// The decode stage's compute entry point for [`BurrauThetaLzDefaults`], as [`latent_defaults`] is for the latent chart.
#[cfg(any(not(target_arch = "spirv"), feature = "base"))]
#[spirv(compute(threads(64)))]
pub fn burrau_theta_lz_defaults(
    #[spirv(global_invocation_id)] id: UVec3,
    #[spirv(uniform, descriptor_set = 0, binding = 0)] uniforms: &DecodeUniforms,
    #[spirv(storage_buffer, descriptor_set = 0, binding = 1)] uv: &[f32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 2)] ic: &mut [u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 3)] tags: &mut [u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 4)] descriptors: &mut [u32],
) {
    entry::<BurrauThetaLzDefaults>(id.x, uniforms, uv, ic, tags, descriptors);
}

/// The decode stage's compute entry point for [`BurrauThetaDeltaMDefaults`], as [`latent_defaults`] is for the latent chart.
#[cfg(any(not(target_arch = "spirv"), feature = "base"))]
#[spirv(compute(threads(64)))]
pub fn burrau_theta_delta_m_defaults(
    #[spirv(global_invocation_id)] id: UVec3,
    #[spirv(uniform, descriptor_set = 0, binding = 0)] uniforms: &DecodeUniforms,
    #[spirv(storage_buffer, descriptor_set = 0, binding = 1)] uv: &[f32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 2)] ic: &mut [u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 3)] tags: &mut [u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 4)] descriptors: &mut [u32],
) {
    entry::<BurrauThetaDeltaMDefaults>(id.x, uniforms, uv, ic, tags, descriptors);
}

/// The decode stage's compute entry point for [`ShapeSphereDefaults`], as [`latent_defaults`] is for the latent chart.
#[cfg(any(not(target_arch = "spirv"), feature = "base"))]
#[spirv(compute(threads(64)))]
pub fn shape_sphere_defaults(
    #[spirv(global_invocation_id)] id: UVec3,
    #[spirv(uniform, descriptor_set = 0, binding = 0)] uniforms: &DecodeUniforms,
    #[spirv(storage_buffer, descriptor_set = 0, binding = 1)] uv: &[f32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 2)] ic: &mut [u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 3)] tags: &mut [u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 4)] descriptors: &mut [u32],
) {
    entry::<ShapeSphereDefaults>(id.x, uniforms, uv, ic, tags, descriptors);
}

/// The decode stage's compute entry point for [`ThirdBodyDefaults`], as [`latent_defaults`] is for the latent chart.
#[cfg(any(not(target_arch = "spirv"), feature = "base"))]
#[spirv(compute(threads(64)))]
pub fn third_body_defaults(
    #[spirv(global_invocation_id)] id: UVec3,
    #[spirv(uniform, descriptor_set = 0, binding = 0)] uniforms: &DecodeUniforms,
    #[spirv(storage_buffer, descriptor_set = 0, binding = 1)] uv: &[f32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 2)] ic: &mut [u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 3)] tags: &mut [u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 4)] descriptors: &mut [u32],
) {
    entry::<ThirdBodyDefaults>(id.x, uniforms, uv, ic, tags, descriptors);
}

/// The decode stage's compute entry point for [`SuvakovPlaneDefaults`], as [`latent_defaults`] is for the latent chart.
#[cfg(any(not(target_arch = "spirv"), feature = "base"))]
#[spirv(compute(threads(64)))]
pub fn suvakov_plane_defaults(
    #[spirv(global_invocation_id)] id: UVec3,
    #[spirv(uniform, descriptor_set = 0, binding = 0)] uniforms: &DecodeUniforms,
    #[spirv(storage_buffer, descriptor_set = 0, binding = 1)] uv: &[f32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 2)] ic: &mut [u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 3)] tags: &mut [u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 4)] descriptors: &mut [u32],
) {
    entry::<SuvakovPlaneDefaults>(id.x, uniforms, uv, ic, tags, descriptors);
}

/// The decode stage's compute entry point for [`SideRatioDefaults`], as [`latent_defaults`] is for the latent chart.
#[cfg(any(not(target_arch = "spirv"), feature = "base"))]
#[spirv(compute(threads(64)))]
pub fn side_ratio_defaults(
    #[spirv(global_invocation_id)] id: UVec3,
    #[spirv(uniform, descriptor_set = 0, binding = 0)] uniforms: &DecodeUniforms,
    #[spirv(storage_buffer, descriptor_set = 0, binding = 1)] uv: &[f32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 2)] ic: &mut [u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 3)] tags: &mut [u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 4)] descriptors: &mut [u32],
) {
    entry::<SideRatioDefaults>(id.x, uniforms, uv, ic, tags, descriptors);
}

/// The decode stage's compute entry point for [`JacobiAcDefaults`], as [`latent_defaults`] is for the latent chart.
#[cfg(any(not(target_arch = "spirv"), feature = "base"))]
#[spirv(compute(threads(64)))]
pub fn jacobi_ac_defaults(
    #[spirv(global_invocation_id)] id: UVec3,
    #[spirv(uniform, descriptor_set = 0, binding = 0)] uniforms: &DecodeUniforms,
    #[spirv(storage_buffer, descriptor_set = 0, binding = 1)] uv: &[f32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 2)] ic: &mut [u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 3)] tags: &mut [u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 4)] descriptors: &mut [u32],
) {
    entry::<JacobiAcDefaults>(id.x, uniforms, uv, ic, tags, descriptors);
}

/// The decode stage's compute entry point for [`BurrauLatticeDefaults`], as [`latent_defaults`] is for the latent chart.
#[cfg(any(not(target_arch = "spirv"), feature = "base"))]
#[spirv(compute(threads(64)))]
pub fn burrau_lattice_defaults(
    #[spirv(global_invocation_id)] id: UVec3,
    #[spirv(uniform, descriptor_set = 0, binding = 0)] uniforms: &DecodeUniforms,
    #[spirv(storage_buffer, descriptor_set = 0, binding = 1)] uv: &[f32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 2)] ic: &mut [u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 3)] tags: &mut [u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 4)] descriptors: &mut [u32],
) {
    entry::<BurrauLatticeDefaults>(id.x, uniforms, uv, ic, tags, descriptors);
}

/// The descriptor writer alone, on given `(m, r, p)`: invocation `i` reads sample `i` of `ic`, as [`write_ic`] wrote it,
/// and writes its `ICDescriptor`, [`descriptor::describe`] at f32, at sample `i` of `descriptors`: the decode stage's
/// own producer, on inputs the f32 decode need not reach, so that a test can read the pole values the GPU stores.
/// With no configuration block, its `rho_angle` is read from the positions; a decode reads it from the configuration
/// block's `(ρ̃, λ̃)`.
/// A pair separation of exactly 0 is one: dd_decoder §3.6 measured the collision pole at f64, where `cos α` at the image
/// of π/2 falls under the rounding of `r₀₁`; at f32, a sweep of the defaults at saturated `α` (`z_α` from 17 to 200,
/// `z_β` on `[−12, 12]`, both mass controls on `[−3, 3]`) found no pair separation of 0.
#[cfg(any(not(target_arch = "spirv"), feature = "base"))]
#[spirv(compute(threads(64)))]
pub fn describe(
    #[spirv(global_invocation_id)] id: UVec3,
    #[spirv(storage_buffer, descriptor_set = 0, binding = 0)] ic: &[u32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 1)] descriptors: &mut [u32],
) {
    let i = id.x as usize;
    if i < ic.len() / ic_words() {
        write_descriptor(descriptors, i, &descriptor::describe(&read_ic(ic, i)));
    }
}

/// dd_generation_root §3.9's `tanh` operator alone ([`tanh_sat`]), one invocation per word: `output[i]` is the
/// operator at the f32 `input[i]`, and an invocation past the input writes nothing. It is not a decode: it lets a test
/// read the operator as the GPU evaluates it, its range included, at arguments the decode reaches only through the
/// links that use it.
#[cfg(any(not(target_arch = "spirv"), feature = "base"))]
#[spirv(compute(threads(64)))]
pub fn link_tanh(
    #[spirv(global_invocation_id)] id: UVec3,
    #[spirv(storage_buffer, descriptor_set = 0, binding = 0)] input: &[f32],
    #[spirv(storage_buffer, descriptor_set = 0, binding = 1)] output: &mut [f32],
) {
    let i = id.x as usize;
    if i < input.len() {
        output[i] = tanh_sat(input[i]);
    }
}
