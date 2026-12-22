//! `SimConfig`, the sim key (gui_state_contract §2): a change to it re-integrates. Each field is one group §2
//! lists; each group's fields come from the contract that owns them, added by the requirements that need them
//! (R-133). At M0 a group is named and empty; the plane and the lock gained theirs with the dev GUI's Manifold view
//! (R-390, "Contract fields").
//!
//! `SimConfig` and its groups serialise in the one canonical serialisation, [`canonical`](super::canonical)
//! (gui_state_contract §2, R-309), JCS (R-318): an object keyed by its field names, an empty group as `{}`. That text is
//! the ViewState record ([`view_state`](super::view_state); R-483 H2).

use std::collections::BTreeMap;

use kernel::generated::links::{LinkParams, Selection};
use ledger::constants::{
    DELTA_SYNC, MU_MAX, Q_MAX, REFINE_TAU, R_COLL, SLICE_AXIS_Z_Q3, WINDOW_SQUARE_CENTRE,
    WINDOW_SQUARE_HALF,
};
use ledger::links::{self as registry, Slot};
use serde::{Deserialize, Serialize};

use super::fast_math::FastMath;

/// The sim key (gui_state_contract §2): every sim-side knob, as a typed field.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SimConfig {
    /// Chart id and params.
    pub chart: Chart,
    /// `z₀`, `q₁`, `q₂`: the slice anchor and the in-plane basis.
    pub plane: Plane,
    /// The slice values.
    pub slice: Slice,
    /// The lock flag, the `z_locked` anchor and the `δ` excursion; lock is chart construction (R-69).
    pub lock: Lock,
    /// Each block's link id and tunable parameter values (R-483 X1).
    pub links: Links,
    /// The integrator occupant.
    pub integrator: Integrator,
    /// The kernel variant: physics, or colour_composition Appendix A's bring-up mode, "the only sim-key item" of
    /// colour_composition §0 (RQ-221). A change re-integrates, as for any sim-key field (caching contract Part 2).
    pub kernel_variant: KernelVariant,
    /// The compute shaders' math mode: the same kernel compiled with the other mode gives other bits, so a change
    /// re-integrates.
    pub fast_math: FastMath,
    /// `T`, `dt`, the thresholds and `eps`.
    pub horizon: Horizon,
    /// The collision radius `r_coll`.
    pub collision: Collision,
    /// The escape rule and whether the first escape label stops the march.
    pub escape: Escape,
    /// The quality settings (§6). Not every quality field is sim-key: `tau`, `render_scale`, `lock_to_native`,
    /// `MAX_REL_DEPTH` and `checkerboard` invalidate nothing.
    pub quality: Quality,
}

impl SimConfig {
    /// What a march is keyed on: this config with the fields the march never reads reset. They are the slice frame, which
    /// only says how the plane's basis was reached; the lock, which moves no start; and the quality group: `tau`,
    /// which the footprint resolve reads after the march; the spread-copy add-on, which is the copy count, each copy its
    /// own entry; the FTLE add-on, which no march reads yet; and the checkerboard, which chooses the landing each texel
    /// shows and never what a record holds there. Every cache of a march compares and keys through this,
    /// never through the whole config: a `tau` edit or an add-on toggled would march every quad again for the same
    /// records. The change that marches the shadow must key the FTLE add-on here.
    pub fn keyed(&self) -> SimConfig {
        SimConfig {
            slice: Slice {
                frame: SliceFrame::along(Z_Q3),
            },
            lock: Lock {
                locked: false,
                z_locked: [0.0; LATENT_DIM],
            },
            quality: Quality::default(),
            ..self.clone()
        }
    }
}

/// Chart id and params (gui_state_contract §2). The view's window on a nonlinear chart's own parameters is chart
/// construction among them, held here (R-69; chart_decoder_contract Part 4, "The lock's construction, defined";
/// REQ-SYS-011), so the ViewState record restores it and one undo of a lock restores it with `z₀` and the lock group.
/// Each physical-quantity axis's mapping is a chart param too, a sim key (R-471 E2, H7; R-506; REQ-CHART-068): a change
/// re-integrates, and the canonical serialisation, so the ViewState record and the export's sidecar, carry it. The
/// other chart params join with the requirements that need them (R-133).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Chart {
    /// Which chart the field decodes, and the parameters only that chart has.
    pub id: ChartId,
    /// The window on a nonlinear chart's parameters; the affine chart reads `(z₀, q₁, q₂)` and not this.
    pub window: Window,
    /// The mapping of each axis, `[horizontal, vertical]`, `warped` by default (gui_state_contract §2); an axis that is
    /// not a physical quantity reads none, and holds the default.
    pub mapping: [Mapping; 2],
    /// The angular momentum `L_z` the decode holds, in the canonical gauge (`Σm = I = G = 1`), where the chart leaves it
    /// free (`kernel::chart::Chart::lz_hold`): each start is moved to the nearest one with this `L_z` (the rest start of
    /// a chart becomes the rigid rotation). `None`, the default, holds nothing: a
    /// key that holds nothing writes `null`, as every field is written. A chart with `L_z` as an axis refuses a hold
    /// (`crate::chart_validate::validate_holds`).
    pub lz_star: Option<f64>,
}

/// The chart the live field decodes (gui_state_contract §2, "chart id and params"), with the parameters that belong
/// to that chart alone, so a latent key cannot carry a mass simplex's shape or masses.
///
/// Serialised `"latent"`, `{"invariant_le":{…}}`, `{"mass_simplex":{…}}`, `{"third_body":{"masses":[m₀,m₁,m₂]}}`,
/// `{"suvakov_plane":{"m3":m₃}}`, `{"burrau_theta_k":{…}}`, `{"burrau_theta_lz":{…}}`, `{"burrau_theta_delta_m":{…}}` or
/// `{"shape_sphere":{…}}`.
///
/// A curved chart (every one but the latent chart, whose tilt is its basis, and the two planes with no slice) holds its
/// own tilt, `tilt`, `null` untilted: the field decodes it, so it is part of the key and of the quad cache's identity.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum ChartId {
    /// The latent chart: its plane `(z₀, q₁, q₂)` is the view, and the window is the unit square.
    #[default]
    Latent,
    /// The `(L_z, E)` chart over one frozen shape and mass pair: `window` is `(s, t)` in `[0, 1]²`.
    InvariantLe {
        /// The frozen configuration controls `(z_α, z_β)`.
        z_cfg: [f64; 2],
        /// The frozen mass controls `(z_μ₁, z_μ₂)`.
        z_mass: [f64; 2],
        /// `K_max`, the kinetic energy at `t = 1`.
        k_max: f64,
        /// `γ_K`, the warp's exponent.
        gamma_k: f64,
        /// The chart's own tilt.
        tilt: Option<ChartTilt>,
    },
    /// The mass simplex at the Burrau shape `ν₀`, released at rest: `window` is `(u, v)` in `[0, 1]²`.
    MassSimplex {
        /// `ν₀ ∈ (0, 1)`.
        nu0: f64,
        /// `ε_m`, the interior buffer.
        eps_m: f64,
        /// The chart's own tilt.
        tilt: Option<ChartTilt>,
    },
    /// The third-body plane `(ξ, η)` at rest (`q̄ = 0`): body 2's position with bodies 0 and 1 at `(∓½, 0)`, released
    /// from rest, every start rescaled to `I = 1`; the free-fall plane. `window` is the `(ξ, η)` rectangle shown.
    ThirdBody {
        /// The masses, positive and summing to 1: one spelling per sim, so 3:4:5 and 6:8:10 are the same key
        /// ([`ChartId::third_body`]).
        masses: [f64; 3],
    },
    /// The Šuvakov plane `(p₁, p₂)`: the outer bodies at `∓1` with the middle body of mass `m₃` between them, the
    /// outer bodies' velocity `(p₁, p₂)` and the middle body's `−2v/m₃`; `window` is the `(p₁, p₂)` rectangle shown.
    SuvakovPlane {
        /// The middle body's mass, in units of the outer bodies', positive and finite
        /// ([`ChartId::suvakov_plane`]).
        m3: f64,
    },
    /// The acute-angle Burrau chart `Φ_θ,K` (chart_reference §4.5): the acute angle `θ` across, both leg orderings where
    /// the range straddles `π/4`, the kinetic energy `K` up, `L_z = 0`; `window` is `(u, v)` in `[0, 1]²`.
    BurrauThetaK {
        /// `[θ_min, θ_max]`, inside `(0, π/2)`.
        theta_range: [f64; 2],
        /// `K_max`, the kinetic energy at `v = 1`.
        k_max: f64,
        /// `γ_K`, the warp's exponent.
        gamma_k: f64,
        /// The chart's own tilt.
        tilt: Option<ChartTilt>,
    },
    /// `Φ_θ,L_z`: `θ` across, `L_z` up over the band `±λ_L·√(2K)` at a fixed `K`.
    BurrauThetaLz {
        /// `[θ_min, θ_max]`, inside `(0, π/2)`.
        theta_range: [f64; 2],
        /// The fixed kinetic energy.
        k: f64,
        /// `λ_L`, the band's fraction of the feasible `√(2K)`.
        lz_fraction: f64,
        /// The held `K`'s warp `(K_max, γ_K)`, which a tilt into the held `K` moves along (`kernel::chart::HeldK`); the
        /// vertical axis's mapping picks the warp or `K` itself.
        held_k: [f64; 2],
        /// The chart's own tilt.
        tilt: Option<ChartTilt>,
    },
    /// The δm strip: `θ` across, the Burrau masses blended toward `m_target` up, at rest.
    BurrauThetaDeltaM {
        /// `[θ_min, θ_max]`, inside `(0, π/2)`.
        theta_range: [f64; 2],
        /// The masses at `v = 1`, summing to 1.
        m_target: [f64; 3],
        /// The chart's own tilt.
        tilt: Option<ChartTilt>,
    },
    /// The shape sphere under its spherical map (`θ = 2π·s`, `φ = π·(1 − t)`), at `I = 1` and fibre phase 0: the shape
    /// across the whole sphere, the masses and momenta the slice centre's; `window` is `(s, t)` in `[0, 1]²`.
    ShapeSphere {
        /// The slice centre's mass block `(z_μ₁, z_μ₂)`.
        z_mass: [f64; 2],
        /// The slice centre's momentum block `(z_q0, …, z_q3)`.
        z_mom: [f64; 4],
        /// The chart's own tilt.
        tilt: Option<ChartTilt>,
    },
}

/// A curved chart's own tilt (chart_decoder_contract Part 4, "Tilt (basis edit)"): the angles as set, in degrees, the
/// map, the two hidden coordinates they tilt into, and the pivot, the chart point the tilt turns about.
///
/// The pivot is held by value, not read from the window: a quad computes under its own rectangle as the window, so a
/// pivot at the window's centre would turn each quad about a different point. Don't derive it from `Chart.window`.
/// The targets' slider spans are the chart's own, fixed per chart (`engine::path::SliderSpan`), and are not stored.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChartTilt {
    /// `τ₁`, degrees.
    pub tau1: f64,
    /// `τ₂`, degrees.
    pub tau2: f64,
    /// The map where both angles tilt into one target.
    pub map: TiltMap,
    /// `τ₁`'s target, a hidden coordinate of the chart.
    pub x: u32,
    /// `τ₂`'s target.
    pub y: u32,
    /// The chart point the tilt turns about, placed at itself with no hidden offset.
    pub pivot: [f64; 2],
}

impl ChartTilt {
    /// The path's tilt spec of these angles, map and targets.
    pub fn spec(&self) -> crate::path::TiltSpec {
        crate::path::TiltSpec {
            tau1: self.tau1,
            tau2: self.tau2,
            map: self.map,
            x: self.x,
            y: self.y,
        }
    }

    /// Whether both angles are 0, so the chart decodes as its own.
    pub fn untilted(&self) -> bool {
        self.tau1 == 0.0 && self.tau2 == 0.0
    }
}

impl ChartId {
    /// The third-body plane of the masses in the ratio `m`, normalised to sum 1; `None` for a mass that is not
    /// positive and finite.
    pub fn third_body(m: [f64; 3]) -> Option<Self> {
        let sum = m[0] + m[1] + m[2];
        let ok = m.iter().all(|x| x.is_finite() && *x > 0.0) && sum.is_finite();
        ok.then(|| ChartId::ThirdBody {
            masses: m.map(|x| x / sum),
        })
    }
}

impl ChartId {
    /// The chart's own tilt, `None` untilted or on a chart that holds none.
    pub fn tilt(&self) -> Option<&ChartTilt> {
        match self {
            ChartId::InvariantLe { tilt, .. }
            | ChartId::MassSimplex { tilt, .. }
            | ChartId::BurrauThetaK { tilt, .. }
            | ChartId::BurrauThetaLz { tilt, .. }
            | ChartId::BurrauThetaDeltaM { tilt, .. }
            | ChartId::ShapeSphere { tilt, .. } => tilt.as_ref(),
            ChartId::Latent | ChartId::ThirdBody { .. } | ChartId::SuvakovPlane { .. } => None,
        }
    }

    /// Whether the chart holds a tilt of its own: every curved chart with a slice.
    pub fn tiltable(&self) -> bool {
        !matches!(
            self,
            ChartId::Latent | ChartId::ThirdBody { .. } | ChartId::SuvakovPlane { .. }
        )
    }

    /// Which axes, `[horizontal, vertical]`, the field reads a mapping for: (L_z, E)'s both, the Burrau `K` charts'
    /// vertical `K`, and `Φ_θ,L_z`'s held `K`'s mode on its vertical row; none elsewhere.
    pub fn mapped_axes(&self) -> [bool; 2] {
        match self {
            ChartId::InvariantLe { .. } => [true, true],
            ChartId::BurrauThetaK { .. } | ChartId::BurrauThetaLz { .. } => [false, true],
            _ => [false, false],
        }
    }

    /// This chart with its own tilt `t`; `None` on a chart that holds none.
    pub fn with_tilt(mut self, t: Option<ChartTilt>) -> Option<Self> {
        match &mut self {
            ChartId::InvariantLe { tilt, .. }
            | ChartId::MassSimplex { tilt, .. }
            | ChartId::BurrauThetaK { tilt, .. }
            | ChartId::BurrauThetaLz { tilt, .. }
            | ChartId::BurrauThetaDeltaM { tilt, .. }
            | ChartId::ShapeSphere { tilt, .. } => *tilt = t,
            ChartId::Latent | ChartId::ThirdBody { .. } | ChartId::SuvakovPlane { .. } => {
                return None
            }
        }
        Some(self)
    }

    /// The Šuvakov plane at middle mass `m3`; `None` for a mass that is not positive and finite.
    pub fn suvakov_plane(m3: f64) -> Option<Self> {
        (m3.is_finite() && m3 > 0.0).then_some(ChartId::SuvakovPlane { m3 })
    }
}

/// How a physical-quantity axis maps `[0, 1]` onto its quantity (R-471 E1, E2; R-506): chart_reference §2.1's warp,
/// the default, or affine onto the warp's range at the slice centre. Serialised `warped` or `linear`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mapping {
    /// The warp: every pixel of `[0,1]²` feasible.
    #[default]
    Warped,
    /// Affine onto the warp's range at the slice centre: its infeasible pixels not a system.
    Linear,
}

impl From<Mapping> for kernel::chart::Mapping {
    /// The kernel's mapping, the chart parameter the dispatch builds the chart with.
    fn from(m: Mapping) -> Self {
        match m {
            Mapping::Warped => kernel::chart::Mapping::Warped,
            Mapping::Linear => kernel::chart::Mapping::Linear,
        }
    }
}

/// The view's window on a nonlinear chart's own parameters (chart_decoder_contract Part 4, "The lock's construction,
/// defined"): the pixel `(s, t)` is the chart point `c + ((2s−1)·h_u, (2t−1)·h_v)`, Part 3's placement of the
/// addressing space applied to the chart's coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Window {
    /// The centre `c`, the chart point of the pixel `(½, ½)`.
    pub centre: [f64; 2],
    /// The half-widths `(h_u, h_v)`.
    pub half: [f64; 2],
}

impl Window {
    /// The window over the chart's whole square `[0,1]²`, where the chart point of the pixel `(s, t)` is `(s, t)`: `Φ`'s
    /// own domain (chart_decoder_contract Part 3), read from the register.
    pub const SQUARE: Window = Window {
        centre: [WINDOW_SQUARE_CENTRE.number(), WINDOW_SQUARE_CENTRE.number()],
        half: [WINDOW_SQUARE_HALF.number(), WINDOW_SQUARE_HALF.number()],
    };

    /// The chart point of the pixel `(s, t)`.
    pub fn at(&self, s: f64, t: f64) -> [f64; 2] {
        [
            self.centre[0] + (s + s - 1.0) * self.half[0],
            self.centre[1] + (t + t - 1.0) * self.half[1],
        ]
    }
}

/// A point or a direction of the latent space `ℝ⁸`, in chart_decoder_contract Part 2's block order: `z[0:2]`
/// configuration, `z[2:6]` momentum, `z[6:8]` mass. Its length is the type's own, as a struct's field widths are
/// (`[u32; 4]`, `ICDescriptor`'s twelve floats): a structural size the corpus defines, not a register constant
/// (dd_generation_root §3.8 registers measured or derived numbers).
pub type Latent = [f64; 8];

/// The latent dimension, `z ∈ ℝ⁸` (chart_decoder_contract Part 2): read from [`Latent`], never written again.
pub const LATENT_DIM: usize = std::mem::size_of::<Latent>() / std::mem::size_of::<f64>();

/// `z₀`, `q₁`, `q₂` (gui_state_contract §2): the affine slice `z(s,t) = z₀ + (2s−1) q₁ + (2t−1) q₂`
/// (chart_decoder_contract Part 3). The view state is this triple: navigation edits it and nothing else (Part 4).
/// Added for the dev GUI's Manifold view (R-390, "Contract fields"); TASK-M2-22 keeps its requirements.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plane {
    /// `z₀`, the slice centre: pan and slice edit it.
    pub z0: Latent,
    /// `q₁`, the basis vector along `s`: zoom, tilt and rotation edit it with `q₂`.
    pub q1: Latent,
    /// `q₂`, the basis vector along `t`.
    pub q2: Latent,
}

/// Slice values (gui_state_contract §2): the slice frame, added for the dev GUI's Tilt section (R-457).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Slice {
    /// The slice frame: the slice normal and the two tilt targets.
    pub frame: SliceFrame,
}

/// The slice frame (gui_state_contract §2): three latent dimension indices, in
/// chart_decoder_contract Part 2's block order, the tilt map and the latent chart's two tilt angles as set. `normal` is
/// the slice normal, the compass cube's D axis, the dimension the slice moves through; `tilt_x` and `tilt_y` are the
/// dimensions `τ₁` and `τ₂` tilt into. Like the lock it is chart construction, so it is undoable; no kernel reads
/// it (the kernel reads `z₀`, `q₁`, `q₂`), so an edit of it alone re-integrates nothing. Each index is a `u32`, as every
/// serialised index is.
///
/// `tilt_map` is the map from `τ₁`, `τ₂` to the basis where both tilt into one target, Tip as sheet by default.
/// `tau1` and `tau2` are the angles as set, in degrees: the basis is computed from them, and under Tip as sheet they
/// may lie past ±90°. All three are required: a record without one is refused. The reading rule below takes the
/// basis's own angles where stored ones do not give it.
///
/// **The rule for a route that writes the basis other than through the angles** (gui_state_contract §2): the
/// stored angles stand while they give the basis, on the frame's axes and targets under its map, at the basis's own
/// scale and rotation, to rounding. A route that writes a basis they do not give (a typed component, a compass steer or
/// pick, a preset, the Tilt reset, Home) writes, in the same history entry, the angles read back from the new basis.
/// The reading is the GUI's (`gui::explore::manifold_view::View::read`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SliceFrame {
    /// The slice normal.
    pub normal: u32,
    /// The dimension `τ₁` tilts the horizontal axis `q₁` into.
    pub tilt_x: u32,
    /// The dimension `τ₂` tilts the vertical axis `q₂` into.
    pub tilt_y: u32,
    /// The tilt map where both angles tilt into one target.
    pub tilt_map: TiltMap,
    /// `τ₁` as set, in degrees.
    pub tau1: f64,
    /// `τ₂` as set, in degrees.
    pub tau2: f64,
}

/// The tilt map with one target and both angles set, serialised `sheet` or `lean`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TiltMap {
    /// "Tip as sheet": the plane turned rigidly by `m = √(τ₁² + τ₂²)` about the in-plane axis `(τ₂ e_a − τ₁ e_b)/m`.
    #[default]
    Sheet,
    /// "Lean each axis": each screen axis a mix of its own coordinate and its target.
    Lean,
}

impl TiltMap {
    /// The map's name in the Tilt section's selector.
    pub fn name(self) -> &'static str {
        match self {
            TiltMap::Sheet => "Tip as sheet",
            TiltMap::Lean => "Lean each axis",
        }
    }
}

/// `z_q3`'s index, the GUI's slice axis before R-459 and the slice frame's default for a plane that does not show it
/// (gui_state_contract §2; chart_decoder_contract Part 2: `z[2:6]` is the momentum block, `z_q3` its last), read from
/// the register.
pub const Z_Q3: u32 = SLICE_AXIS_Z_Q3.number() as u32;

impl SliceFrame {
    /// The frame with the normal and both targets along `axis`: gui_state_contract §2's defaults, all three the slice
    /// axis, so the targets give the one shared target the GUI tilted into before R-457.
    pub const fn along(axis: u32) -> Self {
        Self {
            normal: axis,
            tilt_x: axis,
            tilt_y: axis,
            tilt_map: TiltMap::Sheet,
            tau1: 0.0,
            tau2: 0.0,
        }
    }

    /// The basis `(q₁, q₂)` the stored angles give on the axes `(e_a, e_b)` at the scale `σ` and the rotation `γ`
    /// (radians), toward this frame's targets under its map: the path's `latent_basis`, the one construction the
    /// decoder's basis edit and the engine's tilt leaf share. `None` where a target is one of `a`, `b`.
    pub fn latent_basis(&self, a: u32, b: u32, scale: f64, gamma: f64) -> Option<(Latent, Latent)> {
        use crate::path::{latent_basis, LatentFrame, TiltSpec};
        latent_basis(
            &LatentFrame { a, b, scale, gamma },
            &TiltSpec {
                tau1: self.tau1,
                tau2: self.tau2,
                map: self.tilt_map,
                x: self.tilt_x,
                y: self.tilt_y,
            },
        )
    }
}

/// Lock flag, `z_locked` anchor, `δ` excursion (gui_state_contract §2; R-69): the lock is CPU-side chart
/// construction (chart_decoder_contract Part 4, "The lock"). The flag and the anchor are added for the dev GUI's lock
/// (R-390, "Contract fields"). The excursion is held by the stored pair, `δ = z₀ − z_locked` ([`Lock::excursion`]),
/// the anchor stored, not re-derived (chart_decoder_contract Part 4, "The lock's construction, defined"; R-72): a slice
/// step or a slider move edits `z₀` alone, snap-back clears the hidden part of `δ` (the pin, held in the view beside
/// this group, unmoved: `engine::path::Pin`), and `δ` has no field of its own that could disagree with `z₀`. TASK-M2-23 keeps the lock's requirements (`crate::lock`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lock {
    /// The lock flag.
    pub locked: bool,
    /// The anchor `z_locked`; meaningful while `locked`.
    pub z_locked: Latent,
}

impl Lock {
    /// The excursion `δ = z₀ − z_locked` of the centre `z0` from the anchor while locked; `None` while free.
    pub fn excursion(&self, z0: &Latent) -> Option<Latent> {
        self.locked
            .then(|| std::array::from_fn(|i| z0[i] - self.z_locked[i]))
    }
}

/// The links (gui_state_contract §2; R-483 X1, H1; R-106: the chart's per-block registry entries): one choice per row
/// of the Decoder window, the four momentum controls sharing the Momenta row's (R-479 E1). It is the one place the link
/// ids and their parameter values live; every destination reads them through the canonical serialisation. Every block
/// and every parameter is written even at its default: no field here has `skip_serializing_if` or a serde default
/// (R-483 X2). A text is read only if each block names a registry entry onto that block's codomain and lists exactly
/// that entry's tunable parameters ([`Links::check`]), so a record with a parameter stripped is refused, never read
/// under a default.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, try_from = "LinksText")]
pub struct Links {
    /// The mass block's link, `z[6:8]`.
    pub mass: LinkChoice,
    /// The configuration angle `α`'s link, `z[0]`.
    pub alpha: LinkChoice,
    /// The configuration angle `β`'s link, `z[1]`.
    pub beta: LinkChoice,
    /// The four free momentum controls' link, `z[2:6]`.
    pub momenta: LinkChoice,
}

/// One block's link (R-483 H1): `id` the registry entry's name, `params` each tunable parameter of that entry with its
/// value (`{"mu_max":5}`), a map, `{}` for an entry with none.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LinkChoice {
    /// The registry entry's name (`kernel::generated::links::NAMES`).
    pub id: String,
    /// Each tunable parameter's name and value.
    pub params: BTreeMap<String, f64>,
}

/// [`Links`] as a text holds it, before [`Links::check`].
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LinksText {
    mass: LinkChoice,
    alpha: LinkChoice,
    beta: LinkChoice,
    momenta: LinkChoice,
}

impl TryFrom<LinksText> for Links {
    type Error = String;

    fn try_from(text: LinksText) -> Result<Self, String> {
        let links = Links {
            mass: text.mass,
            alpha: text.alpha,
            beta: text.beta,
            momenta: text.momenta,
        };
        links.check().map(|()| links)
    }
}

/// The blocks, by their `Links` field's name, and the registry slot whose codomain each takes: the momenta the first
/// momentum control's, which the other three share.
const BLOCKS: [(&str, &str); 4] = [
    ("mass", "mass"),
    ("alpha", "alpha"),
    ("beta", "beta"),
    ("momenta", "q0"),
];

/// The registry slot named `name`.
fn slot(name: &str) -> Slot {
    registry::slots()
        .into_iter()
        .find(|s| s.name == name)
        .unwrap_or_else(|| panic!("the link registry has no slot `{name}`"))
}

/// `id`'s choice at the defaults of its tunable parameters (dd_generation_root §3.9's table).
fn at_defaults(id: &str) -> LinkChoice {
    LinkChoice {
        id: id.to_owned(),
        params: registry::tunables()
            .iter()
            .filter(|t| t.entry == id)
            .map(|t| (t.param.to_owned(), t.default))
            .collect(),
    }
}

impl Links {
    /// The default links, each block's slot default (dd_decoder §3), at its parameters' defaults (R-481 A2).
    pub fn defaults() -> Links {
        let [mass, alpha, beta, momenta] = BLOCKS.map(|(_, s)| at_defaults(slot(s).default));
        Links {
            mass,
            alpha,
            beta,
            momenta,
        }
    }

    /// The links of the selection `S`, at its parameters' defaults; `Err` where the four momentum controls' links
    /// differ, which one Momenta row cannot hold (R-479 E1).
    pub fn of<S: Selection>() -> Result<Links, String> {
        let [mass, alpha, beta, q0, q1, q2, q3] = S::LINK_IDS;
        if [q1, q2, q3].iter().any(|q| *q != q0) {
            return Err(format!(
                "the momentum controls' links differ ({q0}, {q1}, {q2}, {q3}): one Momenta row holds one (R-479 E1)"
            ));
        }
        Ok(Links {
            mass: at_defaults(mass),
            alpha: at_defaults(alpha),
            beta: at_defaults(beta),
            momenta: at_defaults(q0),
        })
    }

    /// Each block with its `Links` field's name, in `BLOCKS`' order.
    pub fn blocks(&self) -> [(&'static str, &LinkChoice); 4] {
        [
            (BLOCKS[0].0, &self.mass),
            (BLOCKS[1].0, &self.alpha),
            (BLOCKS[2].0, &self.beta),
            (BLOCKS[3].0, &self.momenta),
        ]
    }

    /// `Ok` if each block names a registry entry onto its slot's codomain (REQ-GEN-013) and lists exactly that entry's
    /// tunable parameters, none missing and none extra (R-483 X2); otherwise each problem, naming its block.
    pub fn check(&self) -> Result<(), String> {
        let mut bad = Vec::new();
        for ((block, choice), (_, s)) in self.blocks().into_iter().zip(BLOCKS) {
            if let Err(e) = registry::select(&slot(s), &choice.id) {
                bad.push(format!("links.{block}: {e}"));
                continue;
            }
            let want: Vec<String> = at_defaults(&choice.id).params.into_keys().collect();
            let got: Vec<String> = choice.params.keys().cloned().collect();
            if got != want {
                bad.push(format!(
                    "links.{block}: `{}` takes the parameters {want:?}, and the record gives {got:?}: none may be \
                     missing, none extra (R-483 X2)",
                    choice.id
                ));
            }
        }
        match bad.is_empty() {
            true => Ok(()),
            false => Err(bad.join("; ")),
        }
    }

    /// The tunable parameters the kernel's `_at` functions read (R-481 G7): `mu_max` from the mass block's choice and
    /// `q_max` from the momenta's. A parameter the chosen entry does not take is read by no link of that block, and
    /// is left at its default.
    pub fn link_params(&self) -> LinkParams<f64> {
        let mut p = LinkParams::<f64>::DEFAULT;
        if let Some(&v) = self.mass.params.get(MU_MAX.name) {
            p.mu_max = v;
        }
        if let Some(&v) = self.momenta.params.get(Q_MAX.name) {
            p.q_max = v;
        }
        p
    }
}

/// The integrator occupant (gui_state_contract §2; integrator_contract Part 2b): the regularisation and the stepper,
/// chosen separately, the occupant their composition (`kernel::regularisation::Composed`). Heggie × RK4 by default,
/// `kernel::regularisation::pairs::Pair::DEFAULT`. A sim key: a change re-integrates.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(deny_unknown_fields)]
pub struct Integrator {
    /// The regularisation slot.
    pub regularisation: Regularisation,
    /// The stepper slot.
    pub stepper: Stepper,
}

impl Integrator {
    /// The kernel's pair: the stepper and the regularisation with its time transformation, Heggie's under Eq. 22
    /// (`kernel::regularisation::heggie::DEFAULT_TIME`) and logH in its logH mode, the ones the field marches.
    pub fn pair(self) -> kernel::regularisation::pairs::Pair {
        kernel::regularisation::pairs::Pair::select(self.stepper.into(), self.regularisation.into())
    }
}

/// The regularisation slot's kinds (integrator_contract Part 2b), by their fixed ids ([`Regularisation::id`]).
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Regularisation {
    /// None: Cartesian, the independent control.
    None,
    /// Aarseth–Zare.
    AarsethZare,
    /// Heggie (global), the default.
    #[default]
    Heggie,
    /// logH.
    #[serde(rename = "logh")]
    LogH,
}

impl Regularisation {
    /// Every kind, in the Run window's order.
    pub const ALL: [Regularisation; 4] = [
        Regularisation::None,
        Regularisation::AarsethZare,
        Regularisation::Heggie,
        Regularisation::LogH,
    ];

    /// The kind's id as a record writes it.
    pub const fn id(self) -> &'static str {
        match self {
            Regularisation::None => "none",
            Regularisation::AarsethZare => "aarseth_zare",
            Regularisation::Heggie => "heggie",
            Regularisation::LogH => "logh",
        }
    }

    /// The kind's name as the app shows it.
    pub const fn label(self) -> &'static str {
        match self {
            Regularisation::None => "none",
            Regularisation::AarsethZare => "Aarseth–Zare",
            Regularisation::Heggie => "Heggie",
            Regularisation::LogH => "logH",
        }
    }
}

impl From<Regularisation> for kernel::regularisation::pairs::Choice {
    /// The pair table's row the field marches: Heggie under Eq. 22, logH in its logH mode.
    fn from(r: Regularisation) -> Self {
        use kernel::regularisation::pairs::{Choice, LogHMode};
        match r {
            Regularisation::None => Choice::None,
            Regularisation::AarsethZare => Choice::AarsethZare,
            Regularisation::Heggie => Choice::Heggie(kernel::regularisation::heggie::DEFAULT_TIME),
            Regularisation::LogH => Choice::LogH(LogHMode::LogH),
        }
    }
}

/// The stepper slot (integrator_contract Part 2b), by fixed ids ([`Stepper::id`]). Euler is the kernel's debug
/// stepper and no choice here.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Stepper {
    /// The kick–drift–kick leapfrog.
    Kdk,
    /// Yoshida-4.
    Yoshida4,
    /// Yoshida-6.
    Yoshida6,
    /// RK4, the default.
    #[default]
    Rk4,
}

impl Stepper {
    /// Every stepper, in the Run window's order.
    pub const ALL: [Stepper; 4] = [
        Stepper::Kdk,
        Stepper::Yoshida4,
        Stepper::Yoshida6,
        Stepper::Rk4,
    ];

    /// The stepper's id as a record writes it.
    pub const fn id(self) -> &'static str {
        match self {
            Stepper::Kdk => "kdk",
            Stepper::Yoshida4 => "yoshida4",
            Stepper::Yoshida6 => "yoshida6",
            Stepper::Rk4 => "rk4",
        }
    }

    /// The stepper's name as the app shows it.
    pub const fn label(self) -> &'static str {
        match self {
            Stepper::Kdk => "KDK",
            Stepper::Yoshida4 => "Yoshida-4",
            Stepper::Yoshida6 => "Yoshida-6",
            Stepper::Rk4 => "RK4",
        }
    }
}

impl From<Stepper> for kernel::occupant::Selection {
    fn from(s: Stepper) -> Self {
        use kernel::occupant::{Occupant, Selection};
        Selection::Production(match s {
            Stepper::Kdk => Occupant::Kdk,
            Stepper::Yoshida4 => Occupant::Yoshida4,
            Stepper::Yoshida6 => Occupant::Yoshida6,
            Stepper::Rk4 => Occupant::Rk4,
        })
    }
}

/// The kernel variant, each a baked kernel (lowering Part 3, "Compute side"; R-41): the physics kernel, or the one
/// debug mode, colour_composition Appendix A's bring-up mode (R-75; `kernel::bringup`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KernelVariant {
    /// The physics kernel.
    Physics,
    /// The bring-up mode: the kernel writes a known pattern instead of physics.
    BringUp,
}

/// The march's clock (docs/design/principia_one_march.md, "One clock"): the horizon `T` and the landing grid `Δ_sync`.
/// The thresholds and `eps` join with what needs them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Horizon {
    /// The single global horizon `T` (canonical_spec; dd_simstate_payload §2): reaching it without escape or collision
    /// is `bounded`. The GUI's `t_max`.
    pub t: f64,
    /// `Δ_sync`, the one sampling grid: the march lands at every `k·Δ_sync`, and Welford, `θ̃`, escape and the stored
    /// landing count are read there. Default 1/8.
    pub delta_sync: f64,
}

impl Horizon {
    /// The horizon `t` on the default grid, `Δ_sync` = 1/8.
    pub fn at(t: f64) -> Self {
        Horizon {
            t,
            delta_sync: DELTA_SYNC.number(),
        }
    }
}

/// The collision radius `r_coll`, a sim key: a change marches again from `t = 0`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Collision {
    /// `r_coll`, a length in canonical units, where the hyperradius `R = 1`: a pair closer than it is a collision. 0
    /// labels only pairs whose f32 positions coincide.
    pub r_coll: f64,
}

/// Don't derive this: a derived default is `r_coll = 0`, which stops labelling collisions wherever a config is filled in
/// by default.
impl Default for Collision {
    fn default() -> Self {
        Self {
            r_coll: R_COLL.number(),
        }
    }
}

/// Quality settings (gui_state_contract §2, §6).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Quality {
    /// The split threshold `tau` on a footprint's `ensemble_spread` (refinement policy § 1). The footprint resolve
    /// reads it and the march never does, so [`SimConfig::keyed`] resets it: a new `tau` marches nothing.
    pub tau: f64,
    /// The Potato and Low tiers' "spread copy" add-on: `E = 1`, one Halton copy beside each sample, where the tier
    /// alone has none. Read under those two tiers only; the tier stays selected.
    pub spread_copy: bool,
    /// The Potato and Low tiers' "FTLE" add-on: the Benettin shadow on, where the tier alone has it off. Read under
    /// those two tiers only; the tier stays selected.
    pub ftle: bool,
    /// When the live set marches half its texels a landing (`crate::checkerboard`). No march record depends on it, so
    /// [`SimConfig::keyed`] resets it: a change marches nothing.
    pub checkerboard: Checkerboard,
}

impl Default for Quality {
    fn default() -> Self {
        Self {
            tau: REFINE_TAU.number(),
            spread_copy: false,
            ftle: false,
            checkerboard: Checkerboard::default(),
        }
    }
}

/// The checkerboard's three states (checkerboard contract §3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Checkerboard {
    /// Whenever the playhead plays forward, with the camera moving or still.
    #[default]
    Permanent,
    /// Only while the playhead plays forward under a moving camera: static playback is drawn whole.
    MotionOnly,
    /// Never.
    Off,
}

impl Checkerboard {
    /// Every state, the default first.
    pub const ALL: [Checkerboard; 3] = [
        Checkerboard::Permanent,
        Checkerboard::MotionOnly,
        Checkerboard::Off,
    ];

    /// The state's name as the Run window shows it.
    pub fn label(self) -> &'static str {
        match self {
            Checkerboard::Permanent => "Permanent",
            Checkerboard::MotionOnly => "Motion only",
            Checkerboard::Off => "Off",
        }
    }
}

/// The escape rules by their fixed ids, `kernel::detect::escape_rule`'s types: Fewbody's is the default, as the
/// kernel's `DefaultRule` is. The ids are written out in [`EscapeRule::id`], never taken from the variants' `Debug`
/// text, so renaming a variant cannot change what a stored record says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EscapeRule {
    /// Fewbody's termination test.
    #[default]
    Fewbody,
    /// Shape closure and the energy sign.
    Closure,
    /// The naive energy baseline.
    EnergyFloor,
    /// The naive distance baseline.
    DistanceFloor,
    /// Chazy's final-motion classifier.
    Chazy,
}

impl EscapeRule {
    /// Every rule, the default first.
    pub const ALL: [EscapeRule; 5] = [
        EscapeRule::Fewbody,
        EscapeRule::Closure,
        EscapeRule::EnergyFloor,
        EscapeRule::DistanceFloor,
        EscapeRule::Chazy,
    ];

    /// The rule's id as a record writes it.
    pub fn id(self) -> &'static str {
        match self {
            EscapeRule::Fewbody => "fewbody",
            EscapeRule::Closure => "closure",
            EscapeRule::EnergyFloor => "energy_floor",
            EscapeRule::DistanceFloor => "distance_floor",
            EscapeRule::Chazy => "chazy",
        }
    }

    /// The kernel type the rule is, `kernel::detect::escape_rule::<name>`.
    pub fn kernel_name(self) -> &'static str {
        match self {
            EscapeRule::Fewbody => "Fewbody",
            EscapeRule::Closure => "Closure",
            EscapeRule::EnergyFloor => "EnergyFloor",
            EscapeRule::DistanceFloor => "DistanceFloor",
            EscapeRule::Chazy => "Chazy",
        }
    }

    /// The tunable parameters the rule takes, which a record lists by name. None today: every rule reads registered
    /// constants, and `tau` and the escape window are `SimUniforms`' (the sim settings the payload carries).
    pub fn tunables(self) -> &'static [&'static str] {
        &[]
    }
}

/// The escape group (gui_state_contract §2): the rule and the stop option, a sim key, so a change re-integrates.
///
/// The plan is unclear here; chose a `params` map beside the rule, as a link carries its parameters, because the
/// brief asks for the rule "with its parameters" and the kernel's rules have none yet. It is written in full and a
/// record is read only if it lists exactly the rule's [`EscapeRule::tunables`] ([`Escape::check`]), so a parameter
/// added later is never read back under a default. Every field is written, none defaulted by serde: a record that
/// drops the rule is refused, not read as Fewbody.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, try_from = "EscapeText")]
pub struct Escape {
    /// The rule that decides an escape.
    pub rule: EscapeRule,
    /// Each tunable parameter of the rule and its value.
    pub params: BTreeMap<String, f64>,
    /// Whether the first escape label stops the march and stays; off, the label is live at the playhead
    /// (`kernel::driver::cadence`'s note). The one source of the engine's `SimUniforms::stop_on_escape`.
    pub stop_on_escape: bool,
}

/// [`Escape`] as a text holds it, before [`Escape::check`].
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EscapeText {
    rule: EscapeRule,
    params: BTreeMap<String, f64>,
    stop_on_escape: bool,
}

impl TryFrom<EscapeText> for Escape {
    type Error = String;

    fn try_from(text: EscapeText) -> Result<Self, String> {
        let escape = Escape {
            rule: text.rule,
            params: text.params,
            stop_on_escape: text.stop_on_escape,
        };
        escape.check().map(|()| escape)
    }
}

impl Escape {
    /// `Ok` if `params` names exactly the rule's tunable parameters, none missing and none extra.
    pub fn check(&self) -> Result<(), String> {
        let want: Vec<&str> = self.rule.tunables().to_vec();
        let got: Vec<&str> = self.params.keys().map(String::as_str).collect();
        match got == want {
            true => Ok(()),
            false => Err(format!(
                "escape: `{}` takes the parameters {want:?}, and the record gives {got:?}: none may be missing, none extra",
                self.rule.id()
            )),
        }
    }
}
