//! The first slice (R-926 items 5 and 6; R-935, RQ-766 (a); REQ-DEC-057, REQ-PERF-120; TASK-M2-86): one real chart
//! at a time put through the route R-926 rules, against today's decode. The CPU evaluates the chart in f64 at each
//! sample, the quad's forward table is the `Ic<f64>` of each sample, one exact node per sample (RQ-766 (a)), each node
//! is narrowed once to `Ic<f32>` and written with `write_ic` as the record the integrator reads, and the CPU reference
//! integrates the records at f32. No new type: today's charts, today's [`Window`] (the latent chart's window its plane
//! `(z₀, q₁, q₂)`), today's record layout (`kernel::stage::decode::ic_words`). No backwards table, no slopes, no blend,
//! no time coordinate, no shader.
//!
//! **The charts** ([`SliceChart`]): the latent chart (`kernel::chart::latent`), the shape sphere under its exponential
//! map (`kernel::chart::shape_sphere`) and the `(L_z, E)` chart (`kernel::chart::invariant`'s [`InvariantLE`], which
//! `kernel::chart::energy`'s `Mapped` wraps, warped on both axes, bit for bit) and the third-body plane at rest
//! (`kernel::chart::third_body`, the free-fall plane), each held at f32, the precision today's
//! decode and the GPU's uniform read; the CPU's f64 evaluation reads the parameters widened, never narrowed
//! (`decode_only_with`), so the f64 route and today's f32 decode start from the same chart (R-649: like for like).
//! Their parameters and REQ-DEC-057's grids are the measurement's, `validation::first_slice`.
//!
//! **A quad** ([`Quad`]): a chart, today's [`Window`] on it, and its samples; sample `(x, y)` of a `w × h` quad is the
//! window's point at `s = (x + ½)/w`, `t = (y + ½)/h`. The latent chart's window is its plane, so its quad's window is
//! [`Window::SQUARE`], `(u, v)` the plane's own coordinates.
//!
//! **Today's decode** ([`today`]): the same source at f32 (`kernel::stage::decode::sample_with::<…, f32>`), at the
//! sample's `(u, v)` rounded once to f32, as the decode stage's dispatch takes it.
//!
//! **The integration** ([`outcome`]): the one loop (`kernel::driver::march::march_rule`) at f32 under the default
//! escape rule, a horizon's validated loop values at the default `Δ_sync` and `η`, the key's collision threshold, Part
//! 3's default `r_coll`, and the key's stop option ([`uniforms`], [`march_key`]), the pair a type parameter. The
//! wrapper's cadence labels collisions and escapes (`kernel::detect`), the escape label live unless the stop option is
//! on; a march neither ends is `bounded` at the horizon, whatever the pair.
//!
//! **The default occupant** ([`HeggieRk4`]): Heggie × RK4 under Eq. 22 (`kernel::regularisation::pairs::Pair::DEFAULT`),
//! at the step-control values the CPU field marches with ([`FieldValues`], `crate::field::heggie_params`'s). KDK,
//! which the first measurement ran on before this occupant was built, is the labelled stand-in beside it.
//!
//! **Domain** (pitfalls §10): a decode and a march from its record, the chart and the window held fixed.

use kernel::chart::{
    InvariantLE, Latent, MassSimplex, ShapeSphere, SideRatio, SuvakovPlane, ThirdBody,
};
use kernel::decode::Ic;
use kernel::detect::collision::CollisionRadius;
use kernel::detect::escape_rule::DefaultRule;
use kernel::driver::march::WrapperUniforms;
use kernel::driver::march::{march_rule, LoopUniforms, Pair};
use kernel::generated::links::Defaults;
use kernel::payload::{sd_detail, sd_state, tm_t_end_step, SimStateBase};
use kernel::regularisation::pairs::DefaultOccupant;
use kernel::regularisation::sync::eta;
use kernel::stage::decode::{
    ic_words, sample_with, write_ic, DecodeOut, DecodeVariant, InvariantLEDefaults, LatentDefaults,
    MassSimplexDefaults, ShapeSphereDefaults, SideRatioDefaults, SuvakovPlaneDefaults,
    ThirdBodyDefaults, UniformChart,
};

use crate::compute::ComputeError;
use crate::contract::fast_math::FastMath;
use crate::contract::sim_config::{
    Chart, ChartId, Collision, Horizon, Integrator, KernelVariant, Links, Lock, Plane, Quality,
    SimConfig, Slice, SliceFrame, Window, Z_Q3,
};
use crate::contract::sim_uniforms::{dt_macro_for, SimUniforms};
use crate::decode_dispatch::decode_only_with;
use crate::dispatch::validate::{validate, DispatchError};
use crate::quadtree::repeat::Repeats;

/// One quad: the chart, today's window on it, and its samples, `size = [w, h]`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quad<C> {
    /// The chart, its parameters at f32.
    pub chart: C,
    /// The window on a curved chart's coordinates; [`Window::SQUARE`] on the latent chart, whose window is its plane.
    pub window: Window,
    /// `[w, h]`, the samples across and up.
    pub size: [usize; 2],
}

impl<C> Quad<C> {
    /// The samples, `w·h`.
    pub fn len(&self) -> usize {
        self.size[0] * self.size[1]
    }

    /// Whether the quad has no sample.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The chart point `(u, v)` of sample `(x, y)`, at f64: the window's point at `((x + ½)/w, (y + ½)/h)`. `x` and
    /// `y` may lie past the quad, a neighbour's point.
    pub fn at(&self, x: i64, y: i64) -> [f64; 2] {
        let s = (x as f64 + 0.5) / self.size[0] as f64;
        let t = (y as f64 + 0.5) / self.size[1] as f64;
        self.window.at(s, t)
    }

    /// The chart point of sample `i`, row by row from the bottom left.
    pub fn uv(&self, i: usize) -> [f64; 2] {
        let w = self.size[0];
        self.at((i % w) as i64, (i / w) as i64)
    }
}

impl<C: SliceChart> Quad<C> {
    /// The repetition of the quad's chart axes ([`crate::quadtree::repeat::Repeats`]): the latent plane's from the
    /// coordinate each direction moves, none on a chart that holds no plane.
    pub fn repeats(&self) -> Repeats {
        Repeats::of_chart(&self.chart.id(), &self.chart.plane())
    }

    /// The chart point a decode takes for sample `i`: [`Quad::uv`] reduced to the first period of each repeating axis
    /// by `repeats` (`self.repeats()`, hoisted by a caller that decodes many). Every sample of one system decodes at
    /// one coordinate, so the records of images agree to the bit; a point already in the first period is unchanged.
    pub fn decode_uv(&self, repeats: &Repeats, i: usize) -> [f64; 2] {
        repeats.reduce(self.uv(i))
    }

    /// The physics sim key this quad decodes under: the chart's id, the window and, on the latent chart, the plane.
    pub fn sim_key(&self) -> SimConfig {
        SimConfig {
            chart: Chart {
                window: self.window,
                id: self.chart.id(),
                mapping: Default::default(),
                lz_star: None,
            },
            plane: self.chart.plane(),
            slice: Slice {
                frame: SliceFrame::along(Z_Q3),
            },
            lock: Lock {
                locked: false,
                z_locked: [0.0; 8],
            },
            links: Links::defaults(),
            integrator: Integrator::default(),
            kernel_variant: KernelVariant::Physics,
            fast_math: Default::default(),
            horizon: Horizon::at(0.0),
            collision: Collision::default(),
            escape: Default::default(),
            quality: Quality::default(),
        }
    }
}

/// A chart of the slice: held at f32, decoded by the decode stage's variant [`SliceChart::Variant`] on the GPU.
pub trait SliceChart: UniformChart + Copy {
    /// The decode stage's variant for the chart under the default links.
    type Variant: DecodeVariant<Chart = Self, Links = Defaults>;

    /// The chart's name in the report.
    const NAME: &'static str;

    /// The chart the sim key names: the latent chart unless the chart carries parameters of its own.
    fn id(&self) -> ChartId {
        ChartId::Latent
    }

    /// The plane the sim key holds: the latent chart's own; zero on a curved chart, which reads its window.
    fn plane(&self) -> Plane {
        Plane {
            z0: [0.0; 8],
            q1: [0.0; 8],
            q2: [0.0; 8],
        }
    }
}

impl SliceChart for Latent<f32> {
    type Variant = LatentDefaults;
    const NAME: &'static str = "latent";

    fn plane(&self) -> Plane {
        let wide = |v: [f32; 8]| v.map(f64::from);
        Plane {
            z0: wide(self.z0),
            q1: wide(self.q1),
            q2: wide(self.q2),
        }
    }
}

impl SliceChart for ShapeSphere<f32> {
    type Variant = ShapeSphereDefaults;
    const NAME: &'static str = "shape-sphere-exponential";
}

impl SliceChart for SuvakovPlane<f32> {
    type Variant = SuvakovPlaneDefaults;
    const NAME: &'static str = "suvakov-plane";

    fn id(&self) -> ChartId {
        ChartId::suvakov_plane(f64::from(self.m3))
            .expect("a Šuvakov-plane chart held with a positive, finite middle mass")
    }
}

/// The third-body plane at rest. A quad's window is the one window on `(ξ, η)`, so the chart's own must be the
/// identity (centre and half `½`, [`crate::field::chart::third_body`]): two windows would compose.
impl SliceChart for ThirdBody<f32> {
    type Variant = ThirdBodyDefaults;
    const NAME: &'static str = "third-body";

    fn id(&self) -> ChartId {
        let m = self.m.map(f64::from);
        ChartId::third_body(m).expect("a third-body chart held with positive, finite masses")
    }
}

/// The side-ratio plane at rest, its own window the identity as the third-body plane's.
impl SliceChart for SideRatio<f32> {
    type Variant = SideRatioDefaults;
    const NAME: &'static str = "side-ratio";

    fn id(&self) -> ChartId {
        let m = self.m.map(f64::from);
        ChartId::side_ratio(m).expect("a side-ratio chart held with positive, finite masses")
    }
}

impl SliceChart for InvariantLE<f32> {
    type Variant = InvariantLEDefaults;
    const NAME: &'static str = "invariant-lz-e";

    fn id(&self) -> ChartId {
        let i = &self.0;
        ChartId::InvariantLe {
            z_cfg: i.z_cfg.map(f64::from),
            z_mass: i.z_mass.map(f64::from),
            k_max: f64::from(i.k_max),
            gamma_k: f64::from(i.gamma_k),
            tilt: None,
        }
    }
}

impl SliceChart for MassSimplex<f32> {
    type Variant = MassSimplexDefaults;
    const NAME: &'static str = "mass-simplex";

    fn id(&self) -> ChartId {
        ChartId::MassSimplex {
            nu0: f64::from(self.nu0),
            eps_m: f64::from(self.eps_m),
            tilt: None,
        }
    }
}

impl SliceChart for kernel::chart::BurrauThetaK<f32> {
    type Variant = kernel::stage::decode::BurrauThetaKDefaults;
    const NAME: &'static str = "burrau-theta-k";

    fn id(&self) -> ChartId {
        ChartId::BurrauThetaK {
            theta_range: self.theta_range.map(f64::from),
            k_max: f64::from(self.k_max),
            gamma_k: f64::from(self.gamma_k),
            tilt: None,
        }
    }
}

impl SliceChart for kernel::chart::BurrauThetaLz<f32> {
    type Variant = kernel::stage::decode::BurrauThetaLzDefaults;
    const NAME: &'static str = "burrau-theta-lz";

    fn id(&self) -> ChartId {
        ChartId::BurrauThetaLz {
            theta_range: self.theta_range.map(f64::from),
            k: f64::from(self.k),
            lz_fraction: f64::from(self.lz_fraction),
            held_k: [
                crate::path::curved::HELD_K_K_MAX,
                crate::path::curved::HELD_K_GAMMA_K,
            ],
            tilt: None,
        }
    }
}

impl SliceChart for kernel::chart::BurrauThetaDeltaM<f32> {
    type Variant = kernel::stage::decode::BurrauThetaDeltaMDefaults;
    const NAME: &'static str = "burrau-theta-delta-m";

    fn id(&self) -> ChartId {
        ChartId::BurrauThetaDeltaM {
            theta_range: self.theta_range.map(f64::from),
            m_target: self.m_target.map(f64::from),
            tilt: None,
        }
    }
}

impl SliceChart for kernel::chart::JacobiAc<f32> {
    type Variant = kernel::stage::decode::JacobiAcDefaults;
    const NAME: &'static str = "jacobi-ac";
}

/// The quad's forward table (R-926 item 6; RQ-766 (a)): the CPU's f64 evaluation at each sample, `decode_only_with`
/// at the sample's `(u, v)` under the quad's sim key, `η_E` off; one exact node per sample, the `Ic<f64>`.
pub fn forward_table<C: SliceChart>(quad: &Quad<C>) -> Result<Vec<Ic<f64>>, ComputeError> {
    // Sized once, not grown by doubling: a doubling `collect` of a 1920 × 1080 table left the reallocations' blocks
    // in macOS malloc's large-allocation cache, and the bench's footprint grew past 3 GB over its runs.
    let mut table = Vec::with_capacity(quad.len());
    forward_table_into(quad, &mut table)?;
    Ok(table)
}

/// [`forward_table`] written into `table`, which is cleared first and keeps its capacity: the same nodes, in a buffer
/// the caller reuses (the bench's split of the timed work, REQ-PERF-120).
pub fn forward_table_into<C: SliceChart>(
    quad: &Quad<C>,
    table: &mut Vec<Ic<f64>>,
) -> Result<(), ComputeError> {
    let key = quad.sim_key();
    table.clear();
    table.reserve(quad.len());
    let repeats = quad.repeats();
    for i in 0..quad.len() {
        let uv = quad.decode_uv(&repeats, i);
        table.push(decode_only_with::<C, Defaults>(&quad.chart, uv, &key, None)?.ic);
    }
    Ok(())
}

/// `ic` narrowed once to f32, each component rounded to the nearest f32 (`as`, IEEE 754's round to nearest, ties to
/// even).
pub fn narrow(ic: &Ic<f64>) -> Ic<f32> {
    Ic {
        m: ic.m.map(|x| x as f32),
        r: ic.r.map(|v| v.map(|x| x as f32)),
        p: ic.p.map(|v| v.map(|x| x as f32)),
    }
}

/// The records the host writes for `table`: each node narrowed once ([`narrow`]) and written with `write_ic` at its
/// sample, the integrator's input buffer, `ic_words` words a sample.
pub fn records(table: &[Ic<f64>]) -> Vec<u32> {
    let mut out = Vec::new();
    records_into(table, &mut out);
    out
}

/// [`records`] written into `out`, which is cleared first and keeps its capacity.
pub fn records_into(table: &[Ic<f64>], out: &mut Vec<u32>) {
    out.clear();
    out.resize(table.len() * ic_words(), 0);
    for (i, node) in table.iter().enumerate() {
        write_ic(out, i, &narrow(node));
    }
}

/// The slice's CPU evaluation of `quad`: its forward table, then its records. What REQ-PERF-120 times.
pub fn evaluate<C: SliceChart>(quad: &Quad<C>) -> Result<Vec<u32>, ComputeError> {
    Ok(records(&forward_table(quad)?))
}

/// Today's decode of `quad`: the decode stage's source at f32 (`sample_with::<C, Defaults, f32>`) at each sample's
/// `(u, v)` rounded once to f32, `η_E` off.
pub fn today<C: SliceChart>(quad: &Quad<C>) -> Vec<DecodeOut<f32>> {
    (0..quad.len())
        .map(|i| {
            let [u, v] = quad.uv(i);
            sample_with::<C, Defaults, f32>(&quad.chart, u as f32, v as f32, None)
        })
        .collect()
}

/// What a march reads from the sim key, as dispatch validates it: the f32 loop values, the landing grid, the collision
/// threshold, the stop option and the compute math mode.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MarchKey {
    /// The loop values at f32 ([`crate::dispatch::validate::Validated::wrapper_uniforms_f32`]).
    pub loop_values: WrapperUniforms<f32>,
    /// `Δ_sync` at f32, the landing grid ([`crate::dispatch::validate::Validated::delta_sync_f32`]).
    pub delta_sync: f32,
    /// The collision threshold of the key's `r_coll` ([`crate::dispatch::validate::Validated::collision_radius`]).
    pub radius: CollisionRadius,
    /// Whether the first escape label stops the march ([`crate::dispatch::validate::Validated::stop_on_escape`]): off,
    /// the default, the label is live; on, the first label ends the march and stays (`kernel::driver::cadence`'s note).
    pub stop_on_escape: bool,
    /// The math mode a GPU march's pipelines are compiled with; the CPU's march has one and ignores it.
    pub fast_math: FastMath,
}

/// The compute uniforms of `sim`: its horizon, its `Δ_sync`, its `r_coll` and its escape group's stop option, every other
/// field Part 3's default. The one place a `SimConfig`'s values become the engine's `SimUniforms`: every march, on the
/// CPU at either width and on the GPU, reads them from here, so no two sides test another `r_coll`.
///
/// Under `none` the key's `Δ_sync` and `N_max` must make whole blocks within the interval step cap
/// ([`crate::dispatch::validate::check_none_interval`]).
pub fn sim_uniforms(sim: &SimConfig) -> Result<SimUniforms, DispatchError> {
    let key = SimUniforms {
        t_horizon: sim.horizon.t,
        dt_macro: dt_macro_for(sim.horizon.t),
        delta_sync: sim.horizon.delta_sync,
        r_coll: sim.collision.r_coll,
        stop_on_escape: sim.escape.stop_on_escape,
        ..SimUniforms::default()
    };
    if sim.integrator.regularisation == crate::contract::sim_config::Regularisation::None {
        crate::dispatch::validate::check_none_grid(key.delta_sync, key.n_max)?;
    }
    Ok(key)
}

/// The march key of `sim`: its [`sim_uniforms`] as dispatch validates them, and its math mode.
pub fn uniforms_for(sim: &SimConfig) -> Result<MarchKey, DispatchError> {
    Ok(MarchKey {
        fast_math: sim.fast_math,
        ..march_key(&sim_uniforms(sim)?)?
    })
}

/// The sim key with horizon `t` and every other field Part 3's default, `dt_macro` the horizon's (R-132), as dispatch
/// validates it: its [`MarchKey`]; dispatch's refusal for a horizon it refuses.
pub fn uniforms(t: f64) -> Result<MarchKey, DispatchError> {
    march_key(&SimUniforms {
        t_horizon: t,
        dt_macro: dt_macro_for(t),
        ..SimUniforms::default()
    })
}

/// The [`MarchKey`] of the sim key `key` as dispatch validates it: its f32 loop values, collision threshold and stop
/// option; dispatch's refusal for a key it refuses.
pub fn march_key(key: &SimUniforms) -> Result<MarchKey, DispatchError> {
    let valid = validate(key)?;
    Ok(MarchKey {
        loop_values: valid.wrapper_uniforms_f32(),
        delta_sync: valid.delta_sync_f32(),
        radius: valid.collision_radius(),
        stop_on_escape: valid.stop_on_escape(),
        fast_math: FastMath::default(),
    })
}

impl MarchKey {
    /// The one loop's values for this key: its `Δ_sync`, the regularisers' default `η`.
    pub fn loop_uniforms(&self) -> LoopUniforms<f32> {
        LoopUniforms::new(&self.loop_values, self.delta_sync, eta::<f32>())
    }
}

/// What a march from one record ends in: its `state` (payload §2) and its `t_end_step`, the completed macro-steps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Outcome {
    /// The outcome class, `sd_state`.
    pub state: u32,
    /// The class's detail, `sd_detail` (payload §2): which body escaped, which pair collided; the class is
    /// `(state, detail)`.
    pub detail: u32,
    /// `t_end_step`.
    pub t_end_step: u32,
}

/// Heggie's step-control values for the default occupant, at either width: at f32 the CPU field's
/// (`crate::field::heggie_params`), which a test holds equal field by field; the GPU survey marches at the same.
pub use kernel::stage::survey::FieldValues;

/// The default occupant, Heggie × RK4 under Eq. 22, at the CPU field's values ([`FieldValues`]).
pub type HeggieRk4 = DefaultOccupant<FieldValues>;

/// The record `ic` integrated by the CPU reference at f32 under `key`'s loop values and collision threshold, the
/// pair `P`: the `SimState` it ends in. The wrapper's cadence labels collision and escape, the escape label live
/// unless the key's stop option is on, when the first label ends the march; a march that ends in neither runs to the
/// horizon `bounded`, unless a regularised march's budget ran out (`running`) or it went non-finite (`sim_failed`).
pub fn march<P: Pair>(ic: &Ic<f32>, key: &MarchKey) -> SimStateBase {
    let u = key.loop_uniforms();
    march_rule::<P, f32, DefaultRule<f32>>(ic, &u, key.radius, key.stop_on_escape, u.landings)
}

/// [`march`]'s [`Outcome`].
pub fn outcome<P: Pair>(ic: &Ic<f32>, key: &MarchKey) -> Outcome {
    outcome_of(&march::<P>(ic, key))
}

/// The [`Outcome`] a march ended in at `s`, read from its words.
pub fn outcome_of(s: &SimStateBase) -> Outcome {
    Outcome {
        state: sd_state(s.packed_a),
        detail: sd_detail(s.packed_a),
        t_end_step: tm_t_end_step(s.times),
    }
}
