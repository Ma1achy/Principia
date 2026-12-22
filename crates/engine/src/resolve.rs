//! `resolve()`: a view's state lowered to what runs. The compute key names the pipeline that marches and the compute
//! uniforms its values; the fragment key names the pipeline that colours and the fragment uniforms its values; the
//! dispatch plan is the quads still to march.
//!
//! The render state reaches the fragment's two outputs alone, so an edit of it dispatches nothing: the plan and both
//! compute outputs are made from the sim config before it is read.

use std::collections::BTreeMap;
use std::fmt;

use render::assemble::Tier;
use render::pipeline_cache::PipelineKey;

use crate::contract::fast_math::FastMath;
use crate::contract::render_state::{GraphError, RenderState};
use crate::contract::sim_config::{KernelVariant, SimConfig};
use crate::contract::sim_uniforms::SimUniforms;
use crate::contract::stain::ramp::Ramp;
use crate::dispatch::validate::{validate, DispatchError};
use crate::first_slice::sim_uniforms;
use crate::quadtree::planner::{plan, Now, Plan, Settings};
use crate::variants::{NoVariant, SurveyVariant};

/// What identifies the compute pipeline a march binds: everything baked into it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ComputeKey {
    /// The survey's entry: the regularisation and the stepper.
    pub survey: SurveyVariant,
    /// The physics, or the bring-up pattern in its place.
    pub bring_up: bool,
    /// The math mode it is compiled with.
    pub fast_math: FastMath,
}

impl ComputeKey {
    /// The key of `sim`'s march; an error where the kernel bakes no such entry.
    // The plan is unclear here; chose the shadow off at every tier because the quads' march stores no exponent yet: the
    // change that marches the shadow takes it from the tier here and in `SimConfig::keyed`.
    pub fn of(sim: &SimConfig) -> Result<Self, NoVariant> {
        Ok(Self {
            survey: SurveyVariant::of_sim(sim, false)?,
            bring_up: sim.kernel_variant == KernelVariant::BringUp,
            fast_math: sim.fast_math,
        })
    }
}

/// One live node's uniform values.
#[derive(Clone, Debug, PartialEq)]
pub struct NodeValues {
    /// Each uniform's value by name, the schema's default where the graph sets none.
    pub params: BTreeMap<String, Vec<f64>>,
    /// The node's ramp, where it has one of its own.
    pub ramp: Option<Ramp>,
}

/// The fragment pipeline's values: a change rebinds and never recompiles.
#[derive(Clone, Debug, PartialEq)]
pub struct FragmentUniforms {
    /// The live nodes' values, by canonical position as the pipeline's node blocks are.
    pub nodes: Vec<NodeValues>,
    /// The playhead's time.
    pub t: f64,
}

/// The five outputs of [`resolve`].
#[derive(Clone, Debug)]
pub struct Resolved {
    /// The compute pipeline.
    pub compute_key: ComputeKey,
    /// Its values, as dispatch accepts them.
    pub compute_uniforms: SimUniforms,
    /// The fragment pipeline.
    pub fragment_key: PipelineKey,
    /// Its values.
    pub fragment_uniforms: FragmentUniforms,
    /// The quads to march, the jobs to drop and the queue's order.
    pub dispatch: Plan,
}

/// What the dispatch plan is made from besides the sim config: the planner's settings, `N` and what is wanted and held.
#[derive(Clone, Copy)]
pub struct Quads<'a> {
    /// The planner's settings.
    pub settings: &'a Settings,
    /// The texels across and up a quad.
    pub n: usize,
    /// The camera, the cells wanted, the quads held and the jobs in flight.
    pub now: Now<'a>,
}

/// Why a view does not resolve.
#[derive(Clone, Debug)]
pub enum ResolveError {
    /// The kernel bakes no entry for the integrator.
    Variant(NoVariant),
    /// Dispatch refuses the compute uniforms.
    Uniforms(DispatchError),
    /// The stain graph has no canonical form.
    Stain(GraphError),
}

impl fmt::Display for ResolveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Variant(v) => write!(f, "no survey entry of {:?}", v.integrator),
            Self::Uniforms(e) => e.fmt(f),
            Self::Stain(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for ResolveError {}

/// The view `sim` and `render` lowered at `tier`. `sim` is the config the quads are anchored on
/// ([`crate::contract::keys::in_plane`]).
pub fn resolve(
    sim: &SimConfig,
    render: &RenderState,
    tier: Tier,
    quads: &Quads<'_>,
) -> Result<Resolved, ResolveError> {
    let compute_key = ComputeKey::of(sim).map_err(ResolveError::Variant)?;
    let compute_uniforms = sim_uniforms(sim).map_err(ResolveError::Uniforms)?;
    validate(&compute_uniforms).map_err(ResolveError::Uniforms)?;
    let dispatch = plan(quads.settings, sim, quads.n, &quads.now);

    let stain = render
        .stain_graph
        .canonical()
        .map_err(ResolveError::Stain)?;
    let fragment_key = PipelineKey::new(stain.stain(), tier);
    let nodes = stain
        .nodes
        .into_iter()
        .map(|n| NodeValues {
            params: n.params,
            ramp: n.ramp,
        })
        .collect();
    Ok(Resolved {
        compute_key,
        compute_uniforms,
        fragment_key,
        fragment_uniforms: FragmentUniforms {
            nodes,
            t: render.playhead.t,
        },
        dispatch,
    })
}
