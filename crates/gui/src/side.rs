//! The engine-side adapter (RQ-247): it constructs the engine the app runs on and says whether it is the mock, which
//! the footer's "mock engine" tag and the window title read (REQ-GUI-167; RQ-248). It hands the app the canvas, §1's
//! sanctioned exception, when the engine side has one, the time source the app's clock reads (RQ-246), the profiler
//! trace the Profiler window reads, in profiler schema v1's shape (R-56; render_gui_spec §G5), and the Stain editor's
//! content and preview (render_gui_spec Part II §1; R-390), drawn through the canvas as the figure is. The figure is
//! drawn at the placement the app gives, the shown figure's rect in the viewport, so with the egui layer hidden it fills
//! the window (R-406); the Chart builder's quick render and the preview never take that placement.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use engine::checkerboard::Checker;
use engine::contract::canvas::Canvas;
use engine::contract::interface::EngineInterface;
use engine::contract::keys::{anchor, in_plane, placed};
use engine::contract::log::{Severity, Source};
use engine::contract::profile::Trace;
use engine::contract::render_state::RenderState;
use engine::contract::sample::{Sample, Start};
use engine::contract::sim_config::{Latent, Plane, SimConfig};
use engine::contract::snapshot::Snapshot;
use engine::contract::store::StateStore;
use engine::contract::view_ui::Transport;
use engine::field::Field;
use engine::field_service::Body;
use engine::frame::transport::Figure;
use engine::hover::HoverKey;
use engine::inspector::gpu_trace::TraceKey;
use engine::inspector::ic_edit::PlainIc;
use engine::inspector::readouts::Orbit;
use engine::inspector::routing::Routed;
use engine::quadtree::adaptive;
use engine::quadtree::cache::{QuadCache, QuadKey, Source as KeySource};
use engine::quadtree::device::Device;
use engine::quadtree::draw;
use engine::quadtree::frontier::{self, Frontier};
use engine::quadtree::grid::{self, Grid};
use engine::quadtree::motion::{self, Motion, MotionSettings};
use engine::quadtree::planner::{self, JobId, MarchCount, QuadSource, Settings, StandIn};
use engine::quadtree::resolve::{self, QuadResolve};
use engine::quadtree::state::{Facts, QuadState};
use engine::quadtree::{Quad, QuadAddress, ViewMap};

use crate::clock::time::Instant;
use crate::clock::{TimeSource, WallClock};
use crate::layout::{Layout, Placement};

pub(crate) mod memory;

pub use memory::Reading as MemoryReading;

/// What the app needs from the engine side.
pub trait EngineSide {
    /// The engine, through its GUI-facing interface only.
    type Engine: EngineInterface;

    /// The engine.
    fn engine(&mut self) -> &mut Self::Engine;

    /// Whether the engine is the mock.
    fn is_mock(&self) -> bool;

    /// The canvas the field is drawn through over its whole viewport; `None` draws none.
    fn canvas(&self) -> Option<Arc<dyn Canvas>>;

    /// The canvas the figure is drawn through, the field at `placement` in its viewport (R-406); `None` draws no
    /// figure.
    fn figure(&self, placement: Placement) -> Option<Arc<dyn Canvas>>;

    /// The figure as the app draws it this frame, told before [`EngineSide::figure`]: its viewport in pixels, the
    /// pixels it is clipped to and the canvas background (R-406; R-467 D2). Nothing by default: the real engine's
    /// frame loop is TASK-M8-05's.
    fn figure_view(&mut self, _view: FigureView) {}

    /// Fit's scale this frame, `None` outside Fit (R-468 E2, E3), told before [`EngineSide::show_span`]: the figure's
    /// screen scale, which asks for finer quads. No `SetField`. Nothing by default: the real engine's Fit is
    /// REQ-GUI-230's.
    fn fit(&mut self, _k: Option<f64>) {}

    /// Whether the figure shows a picture the view has left, blurred, and none of its own: it is there to look at and no
    /// reading or export is of it.
    fn stale(&self) -> bool {
        false
    }

    /// The span of the field the figure shows this frame, `[s₀, t₀, s₁, t₁]` of the field's `[0, 1]²`, `t` Y-up: the
    /// engine side computes only what of it it does not already hold, keeping what it has, so a canvas resized by a
    /// splitter or by F3 is re-framed, never re-integrated (R-406; R-462 J4). It is no `SetField`: the contract has no
    /// viewport field.
    fn show_span(&mut self, span: [f64; 4]);

    /// The quad's texel resolution `N`, told each frame before [`EngineSide::show_span`]. Nothing by default: the mock
    /// has no quad.
    fn set_quad_resolution(&mut self, _n: usize) {}

    /// `E`, the supersampling copies each quad is computed as beside its centres (the Run window's quality), told each
    /// frame. Nothing by default: the mock has no quad.
    fn set_copies(&mut self, _e: u32) {}

    /// The colours under the figure's lines (`explore::lines`): the quad's outcome colours over `background`;
    /// `None` where there is no field to read.
    fn figure_ground(&self, _background: [u8; 3]) -> Option<FigureGround> {
        None
    }

    /// The quad's samples for the contour sets read at the playhead; `None` where the records hold none.
    fn figure_scalars(&self) -> Option<FigureScalars> {
        None
    }

    /// The plane the figure's quads are cells of and where the view is on it, for the lines evaluated on the chart's
    /// decode; `None` where the side has no chart.
    fn figure_plane(&self) -> Option<FigurePlane> {
        None
    }

    /// Where the quad drawn is on the figure and what it is, for the debug overlay; `None` where there is none.
    fn quad_overlay(&self) -> Option<QuadOverlay> {
        None
    }

    /// The chart's primary square `[0,1]²` of its own parameters as the figure shows it, `[s₀, t₀, s₁, t₁]` in the
    /// figure's coordinates, past `[0, 1]` wherever the view is panned or zoomed off it; `None` where the side has no
    /// chart square to show. Not the view's own square, which is `[0, 1]²` of the figure whatever the pan.
    fn chart_square(&self) -> Option<[f64; 4]> {
        None
    }

    /// The time source the app's clock reads; `None` holds the clock.
    fn time_source(&mut self) -> Option<&mut dyn TimeSource>;

    /// Whether the figure stands whole at the playhead's landing, however many frames that took: the one thing the
    /// playback clock waits for before it moves the playhead on. A side that brings a landing in over several frames
    /// answers false until the last of them. By default there is nothing to wait for: the mock's figure is drawn at any
    /// time at once.
    fn landing_whole(&self) -> bool {
        true
    }

    /// Told the transport each frame before the figure is painted; where the figure stands for the playback clock:
    /// [`EngineSide::landing_whole`], and, where the transport loops, whether every visible sample has latched.
    fn standing(&mut self, _transport: Transport) -> Figure {
        Figure {
            at_playhead: self.landing_whole(),
            latched: false,
        }
    }

    /// While a scrub re-integrates, how far it has come, `0` to `1`: Time reads it as "refining · N%". On the real
    /// side it is the view's quads at the playhead's landing over the view's quads, from the frame the playhead's
    /// landing moves to the first frame the figure is drawn there, which reads 1. None by default: the mock
    /// re-integrates nothing.
    fn refining(&self) -> Option<f64> {
        None
    }

    /// Takes in the quads finished since the last frame and updates [`Self::refining`], before the frame's panels read
    /// the side: the figure painted later in the frame is then the one the reading is of. Don't drop the call or move
    /// it after the panels: Time would read 100% a frame after the figure reached the playhead.
    fn collect(&mut self) {}

    /// The region of the figure `view = [s₀, t₀, s₁, t₁]` as the engine measures it: clipped to the quad the figure
    /// draws; none where the side draws no quad, or the view leaves nothing of it.
    fn measure_region(&self, _view: [f64; 4]) -> Option<RegionKey> {
        None
    }

    /// What marches a measurement's grid off the frame: the figure's own backend and the device it computes on; none
    /// where no thread may call it.
    fn measure_backend(&self) -> Option<crate::dimension::Backend> {
        None
    }

    /// The profiler trace, schema v1 (R-56), the Profiler window shows; `None` when the engine side has none.
    fn trace(&self) -> Option<&Trace>;

    /// The Stain editor's content for the stain as it stands: its library, assembled code, per-node code and Problems;
    /// `None` draws the panes empty.
    fn stain_content(&self) -> Option<crate::stain::Content>;

    /// The canvas the Stain editor's preview is drawn through, in the stain's look as it stands; `None` draws no
    /// preview.
    fn preview(&self) -> Option<Arc<dyn Canvas>>;

    /// Asks the engine side to recompile the stain (the Problems pane's Recompile).
    fn recompile(&mut self);

    /// Whether the stain is compiling in the background, or the field is still being computed, so the app draws on
    /// until it is done though no input comes.
    fn compiling(&self) -> bool {
        false
    }

    /// Why the field is not drawn, as a short message of labels and values: the app shows it where the figure would
    /// be. None by default: the mock integrates nothing, so nothing is refused.
    fn failure(&self) -> Option<String> {
        None
    }

    /// The Run window's scheduler controls, sent each frame. Nothing by default: the mock plans nothing.
    fn set_planner(&mut self, _controls: PlannerControls) {}

    /// Whether the quads come from the stand-in source, so the Run window opens its switch on it.
    fn stand_in(&self) -> bool {
        false
    }

    /// Whether the field's quads are computed on the GPU, so the Run window opens its switch on it.
    fn on_gpu(&self) -> bool {
        false
    }

    /// Why the field cannot be computed on the GPU, where it cannot: the Run window shows it beside its switch.
    fn gpu_refused(&self) -> Option<String> {
        Some(NO_GPU_SOURCE.to_owned())
    }

    /// The planner's queue as the quad overlay draws it. None by default.
    fn quad_queue(&self) -> Option<QuadQueue> {
        None
    }

    /// The Run window's Recompute: the field again for the sim key as it stands, though it is the one drawn. Nothing
    /// by default: the mock integrates nothing.
    fn recompute(&mut self) {}

    /// The Run window's Cancel: stops the field being computed, keeping the picture drawn. Nothing by default.
    fn cancel_compute(&mut self) {}

    /// Whether an export waits on the figure: the side then computes every texel at the playhead's landing, none a
    /// landing behind. Nothing by default: the mock draws whole.
    fn exporting(&mut self, _waiting: bool) {}

    /// Whether the figure is whole for an export: every cell at the playhead's landing, every texel there and none a
    /// landing behind, or nothing more to come (halted, held, failed or refused). True by default.
    fn whole(&self) -> bool {
        true
    }

    /// Whether the field is being computed in the background, so the app draws on until its frames are in.
    fn computing(&self) -> bool {
        false
    }

    /// The samples of the field's job done and the samples it marches, `(done, total)`; none where there is no job or
    /// the engine side cannot say how far it is (the indicator then shows no bar).
    fn progress(&self) -> Option<(u64, u64)> {
        None
    }

    /// What the quads' source marched since the last frame and what it keeps between landings: the Run window's
    /// readout. None where the side has no source, as the mock has none.
    fn marched(&self) -> Option<MarchCount> {
        None
    }

    /// What the computed quads hold against their budget: the Run window's readout. None where the side has no source.
    fn memory(&self) -> Option<MemoryReading> {
        None
    }

    /// Holds (`true`) or releases (`false`) the field's computing: while held nothing is submitted or polled, and a
    /// Recompute asked for meanwhile runs on release. The device prompt holds it until its OK. Nothing by default: the
    /// mock integrates nothing.
    fn hold_compute(&mut self, _held: bool) {}

    /// Whether the egui layer is shown, told each frame before [`EngineSide::show_span`]. Shown, the real side's
    /// quads cover the field's `[0, 1]²` only, whatever span the figure shows; hidden, they cover the span. Nothing by
    /// default: the mock follows the span either way.
    fn layer_shown(&mut self, _shown: bool) {}

    /// The trajectory of the pixel under the cursor, traced on the figure, with that pixel's outcome label; `None`
    /// where the cursor is on no pixel of the field or the engine side traces nothing.
    fn hover_path(&self) -> Option<HoverPath> {
        None
    }

    /// The traces on the figure of the runs from `orbits`, the pinned and kept orbits' starts, one for each; `None` for
    /// one whose run is not in yet, or where the engine side traces nothing.
    fn orbit_paths(&mut self, orbits: &[Start]) -> Vec<Option<HoverPath>> {
        vec![None; orbits.len()]
    }

    /// The sample of the trajectory under the cursor, for the Trajectory panel: what the real engine's hover traces,
    /// read at the snapshot's playhead. `None` where there is none, which is every frame of the mock, whose snapshot
    /// carries its own.
    fn hover_sample(&self, _snapshot: &Snapshot) -> Option<Sample> {
        None
    }

    /// `computeIC` (trajectory_viewing §1, §6): the sample of the IC `ic`, given at the figure point `at`, integrated
    /// under the sim key as it stands and read at the playhead, as the hover's sample is. `None` when the engine side
    /// has none.
    fn compute_ic(&mut self, ic: &Latent, at: [f64; 2]) -> Option<Sample>;

    /// `sample`'s own orbit integrated again under the sim key as it stands; `None` when the engine side has none.
    fn reintegrate(&mut self, sample: &Sample) -> Option<Sample> {
        self.compute_ic(&sample.ic, sample.at)
    }

    /// The Inspector's `computeIC` (render_gui_spec §G8; trajectory_viewing §1): the picked IC at the latent point `z`,
    /// marched under `sim` at f64 on the CPU with its path. `None` where the sim key or the decode is refused.
    fn inspect_ic(&mut self, sim: &SimConfig, z: &Latent) -> Option<Orbit> {
        engine::inspector::readouts::compute_ic(sim, z).ok()
    }

    /// The Inspector's `computeICState`: the IC pane 1 built, in any frame and at any scale, its masses as ratios and
    /// its momenta `mᵢvᵢ`, routed (`engine::inspector::routing`): below the conditioning threshold integrated through
    /// its latent point with its canonical state `C(x)` marched beside it and the two compared, past it `C(x)` marched
    /// alone and flagged; each at f64 on the CPU with its path. `None` where it has no such state or the sim key is
    /// refused.
    fn inspect_state(&mut self, sim: &SimConfig, ic: &PlainIc) -> Option<Routed> {
        engine::inspector::routing::inspect(sim, ic).ok()
    }

    /// Asks for the CPU / GPU comparison of `key` (honesty_precision §3), replacing any in flight; `false` where the
    /// engine side runs none.
    fn compare(&mut self, _key: TraceKey) -> bool {
        false
    }

    /// The comparison asked for last, once delivered.
    fn compared(&mut self) -> Option<engine::inspector::gpu_trace::Delivered> {
        None
    }
}

/// A trace as the figure draws it: the hover's, the pinned orbit's or a kept one's.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HoverPath {
    /// The path on the figure, each state's `(s, t)`; `None` where the state has no value on the plane, which breaks
    /// the line. Empty while the march is not in.
    pub points: Vec<Option<[f64; 2]>>,
    /// Whether the march ran to its end, or was cut short (under its budget, while the cursor moves).
    pub complete: bool,
    /// The pixel's outcome, as the field colours it.
    pub label: Option<String>,
    /// The ink of each point: 1 on the slice, falling off it.
    pub ink: Vec<f32>,
    /// Each sync boundary's time and its index into `points`: where the time ticks and the arrows sit.
    pub marks: Vec<(f64, usize)>,
    /// How the run ended, for the end icon; none before the march is in.
    pub ending: Option<Ending>,
}

impl HoverPath {
    /// The path of `trace` along the line `(points, ink, marks)` on a plane `map` carries to the figure, unlabelled.
    fn of(
        trace: &engine::hover::Trace,
        (points, ink, marks): (
            impl Iterator<Item = Option<[f64; 2]>>,
            Vec<f32>,
            &[(f64, usize)],
        ),
        map: &ViewMap,
    ) -> Self {
        Self {
            points: points.map(|p| p.map(|p| map.plane_to_view(p))).collect(),
            complete: trace.complete,
            label: None,
            ink,
            marks: marks.to_vec(),
            ending: match (&trace.outcome, trace.complete) {
                (Some(o), _) => Ending::of(Some((o.state, o.detail))),
                (None, false) => Some(Ending::Incomplete),
                (None, true) => None,
            },
        }
    }
}

/// How a traced run ended, as the end icon shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    /// One body escaped: its index, 0 to 2.
    Escape(u8),
    /// All three unbound.
    Ejection,
    /// A pair collided: 0 for 1–2, 1 for 1–3, 2 for 2–3.
    Collision(u8),
    /// Two or more pairs collided at once.
    Triple,
    /// Nothing happened by the horizon.
    Horizon,
    /// The march was cut short.
    Incomplete,
}

impl Ending {
    /// The ending of a run whose outcome is `state` and `detail` (the payload's codes: state 0 escape, 1 bounded, 2
    /// collision; detail the body or pair, 3 for all of them), or of a cut march.
    pub fn of(outcome: Option<(u32, u32)>) -> Option<Self> {
        Some(match outcome? {
            (0, 3) => Self::Ejection,
            (0, body) => Self::Escape(body as u8),
            (2, 3) => Self::Triple,
            (2, pair) => Self::Collision(pair as u8),
            (1, _) => Self::Horizon,
            _ => return None,
        })
    }
}

/// A region of the figure to measure, as the side resolves it: the sim key it is computed under and where it is.
#[derive(Clone, Debug, PartialEq)]
pub struct RegionKey {
    /// The key the quad the region is read from was computed under.
    pub sim: SimConfig,
    /// The region in the plane's own coordinates, `[u₀, v₀, u₁, v₁]`, clipped to the quad.
    pub plane: [f64; 4],
    /// The same region on the figure's `(s, t)` coordinates, `[s₀, t₀, s₁, t₁]`.
    pub view: [f64; 4],
    /// Whether the region is marched on worker threads.
    pub parallel: bool,
}

/// The Run window's scheduler controls.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlannerControls {
    /// Foveation: the quads under the pointer first, the periphery coarser while the camera moves.
    pub foveation: bool,
    /// `w_f`, the focus's weight.
    pub focus_weight: f64,
    /// Quads of hash colour after counted delays instead of the field.
    pub stand_in: bool,
    /// The field's quads computed on the GPU, not the CPU.
    pub gpu: bool,
    /// The frame's time in seconds: what the gesture's debounce counts against.
    pub time: f64,
    /// Whether a gesture asks only for the coarse cover.
    pub motion: bool,
    /// Whether the adaptive tree grows below the view's cover.
    pub refine: bool,
    /// `MAX_REL_DEPTH`: the levels past the camera's the tree may go.
    pub max_rel_depth: u32,
    /// The frame budget in ms, `None` for best effort: what a paced source spends a frame.
    pub frame_budget_ms: Option<f64>,
}

/// The planner's queue on the figure: what the overlay shows beside each quad's state.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct QuadQueue {
    /// The quads still to compute, in the planner's priority order, each with its rectangle on the figure.
    pub ranked: Vec<(QuadAddress, [f64; 4])>,
    /// The quads whose jobs the last plan cancelled, each with its rectangle on the figure.
    pub cancelled: Vec<(QuadAddress, [f64; 4])>,
    /// The jobs the source holds.
    pub in_flight: usize,
}

/// What the quad debug overlay draws: each quad of the grid, where it is on the figure and what state it is in.
#[derive(Clone, Debug, PartialEq)]
pub struct QuadOverlay {
    /// The grid's quads, nearest the view's centre first.
    pub quads: Vec<OverlayQuad>,
    /// The level of the grid's cells ([`QuadAddress::level`]): negative is coarser than the root.
    pub level: i32,
    /// The texels across and up of each quad.
    pub n: usize,
    /// The quads the cache holds and their bytes.
    pub cache: CacheUse,
    /// The device the quads are keyed on: a quad another device computed is not drawn.
    pub device: Device,
    /// The tree's stops weighed by the subtree each forecloses ([`adaptive::Tree::breakdown`]), the most first.
    pub stops: Vec<adaptive::Stop>,
    /// The live tree's resident, computed and merged quads ([`adaptive::live::Counts`]).
    pub live: adaptive::live::Counts,
    /// The persistent frontier's size, margin and audit.
    pub frontier: FrontierReadout,
    /// The resolve of each quad of the grid whose copies are all held ([`engine::quadtree::resolve`]).
    pub resolves: HashMap<QuadAddress, Arc<QuadResolve>>,
    /// The threshold the resolves are against.
    pub tau: f64,
    /// The quads the trust rule refused a Floor ([`adaptive::Tree::refused_by_trust`]).
    pub refused_by_trust: usize,
    /// The quads the 2:1 balance made ([`adaptive::Tree::balance_forced`]).
    pub balance_forced: usize,
}

/// The quads the side asks for under `tree`, at most `cap` but never fewer than the picture's: the criterion's off-screen
/// quads come after the picture's and only while the cap has room. Past it they would evict the picture's own.
pub(crate) fn asked(tree: &adaptive::Tree, cap: usize) -> Vec<QuadAddress> {
    let mut asked = tree.drawn();
    let room = cap.saturating_sub(asked.len());
    asked.extend(tree.beyond().into_iter().take(room));
    asked
}

/// The persistent frontier ([`engine::quadtree::frontier`]) as the quad lines read it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FrontierReadout {
    /// The quads it holds: every quad the view asks the planner for.
    pub entries: usize,
    /// Of them, the quads the view does not see: the criterion's off-screen quads.
    pub margin: usize,
    /// The passes after which its order was checked against the planner's from-scratch rank.
    pub audits: u64,
    /// Of them, those where the two disagreed.
    pub disagreements: u64,
    /// The last check: `None` before any.
    pub last: Option<bool>,
}

/// The footprint resolves of the quads drawn, kept while the anchor, `N`, the copies drawn and the landing stand.
#[derive(Default)]
pub(crate) struct Resolves {
    /// The anchor, `N`, the copies a footprint and the landing the resolves were made under.
    under: Option<(SimConfig, usize, u32, Option<u32>)>,
    pub(crate) quads: HashMap<QuadAddress, Arc<QuadResolve>>,
}

impl Resolves {
    /// Starts afresh where the anchor, `N`, the copies a footprint or the landing differ from those the resolves were
    /// made under.
    pub(crate) fn under(
        &mut self,
        anchor: &SimConfig,
        n: usize,
        copies: u32,
        landing: Option<u32>,
    ) {
        let under = (anchor.clone(), n, copies, landing);
        if self.under.as_ref() != Some(&under) {
            *self = Self {
                under: Some(under),
                quads: HashMap::new(),
            };
        }
    }

    /// Resolves the quad at `address` from its `copies` planes in `cache` at `landing`, each through its image; whether
    /// it was. A quad
    /// with a copy `held` does not count, or held without records, is not. Don't resolve through
    /// [`draw::copy_body`]'s stand-in of copy 0 for a copy still to come: `E + 1` identical copies read as a spread of
    /// 0, a quad resolved before it is computed.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn resolve(
        &mut self,
        cache: &QuadCache,
        anchor: &SimConfig,
        address: QuadAddress,
        (n, copies): (usize, u32),
        repeats: &engine::quadtree::repeat::Repeats,
        (source, landing): (&KeySource, Option<u32>),
        held: &dyn Fn(&QuadKey) -> bool,
    ) -> bool {
        let key = |k: u32| {
            QuadKey::of_copy(anchor, &Quad { address, n }, source.clone(), k).at_landing(landing)
        };
        if !(0..copies).all(|k| held(&key(k))) {
            return false;
        }
        if !draw::one_flavour(cache, &key, copies) {
            return false;
        }
        let bodies: Vec<_> = (0..copies)
            .filter_map(|k| draw::copy_body(cache, repeats, address, n, &key, k))
            .collect();
        let stored: Vec<_> = bodies
            .iter()
            .filter_map(|b| match b.as_ref() {
                Body::Stored(s) => Some(s),
                Body::Outcomes { .. } => None,
            })
            .collect();
        if stored.len() != copies as usize {
            return false;
        }
        match resolve::quad(&stored, address.level, anchor.quality.tau) {
            Ok(r) => {
                self.quads.insert(address, Arc::new(r));
                true
            }
            Err(_) => false,
        }
    }
}

/// One quad of the grid on the overlay.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OverlayQuad {
    /// The quad's rectangle on the figure, `[s₀, t₀, s₁, t₁]`, in the figure's own `(s, t)` coordinates.
    pub rect: [f64; 4],
    /// Its address.
    pub address: QuadAddress,
    /// Where it is in the cache and the queue.
    pub state: QuadStatus,
    /// The state the planner and the cache give it ([`engine::quadtree::state`]): what the cache-state labels name.
    pub quad_state: QuadState,
    /// The held ancestor the picture draws this cell from while it is not held itself.
    pub stale_from: Option<QuadAddress>,
    /// Where the cell is a leaf of the adaptive tree: the quad it shows, its depth and why it stopped.
    pub leaf: Option<LeafOf>,
}

/// A leaf of the adaptive tree as the overlay labels it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LeafOf {
    /// The quad whose texels the leaf shows: the cell's own, or the quad it is a quadrant of.
    pub from: QuadAddress,
    /// Levels below the view's cover.
    pub depth: i32,
    /// Why it stopped.
    pub decision: adaptive::Decision,
    /// A merge re-formed it: the live tree released the quads under it ([`adaptive::live::Live::merged_back`]).
    pub merged: bool,
}

/// Where a quad of the grid is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuadStatus {
    /// Held in the cache, computed by a pass since it entered the grid.
    Computed,
    /// Held in the cache from before: drawn with no pass.
    FromCache,
    /// The pass in hand computes it.
    Computing,
    /// Not held; waiting for its turn.
    Queued,
    /// Its pass failed.
    Failed,
}

/// How full the quad cache is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CacheUse {
    /// The quads held.
    pub quads: usize,
    /// Their bytes.
    pub bytes: usize,
    /// The budget in bytes.
    pub budget: usize,
}

/// The figure's colours as the lines over it read them: the quad's field as 8-bit sRGB over a background.
#[derive(Clone, Debug, PartialEq)]
pub struct FigureGround {
    /// The quad's rectangle in the figure's `(s, t)`, `[s₀, t₀, s₁, t₁]`.
    pub rect: [f64; 4],
    /// The quad's samples across and up.
    pub size: [usize; 2],
    /// The samples as RGBA8, rows from the top; alpha 0 is a sample the canvas background shows through.
    pub rgba: Vec<u8>,
    /// The canvas background.
    pub background: [u8; 3],
}

impl FigureGround {
    /// The sRGB colour at the figure point `view`: the nearest sample's inside the quad, the background elsewhere.
    pub fn at(&self, view: [f64; 2]) -> [u8; 3] {
        let [s0, t0, s1, t1] = self.rect;
        let (fx, fy) = ((view[0] - s0) / (s1 - s0), (view[1] - t0) / (t1 - t0));
        if !(0.0..1.0).contains(&fx) || !(0.0..1.0).contains(&fy) {
            return self.background;
        }
        let x = ((fx * self.size[0] as f64) as usize).min(self.size[0] - 1);
        // The samples are rows from the top; `t` is up.
        let row = self.size[1] - 1 - ((fy * self.size[1] as f64) as usize).min(self.size[1] - 1);
        let k = 4 * (row * self.size[0] + x);
        match self.rgba.get(k..k + 4) {
            Some(&[r, g, b, a]) if a != 0 => [r, g, b],
            _ => self.background,
        }
    }
}

/// The plane the figure's quads are cells of, and the view on it.
#[derive(Clone, Debug, PartialEq)]
pub struct FigurePlane {
    /// The key the quads are computed under, less what no decode reads.
    pub anchor: SimConfig,
    /// The view's map to the anchor's plane.
    pub map: ViewMap,
}

/// The quantities a contour set at the playhead reads, one value per field sample, from the records the picture draws.
#[derive(Clone, Debug, PartialEq)]
pub struct FigureScalars {
    /// Which payload the samples are of: a contour set is evaluated again when it changes.
    pub id: u64,
    /// The quad's rectangle in the figure's `(s, t)`, `[s₀, t₀, s₁, t₁]`.
    pub rect: [f64; 4],
    /// The quad's samples across and up.
    pub size: [usize; 2],
    /// The quantities' names, as an expression writes them.
    pub names: Vec<&'static str>,
    /// Each quantity's samples, rows from the bottom (`t` up); NaN where a record has no value.
    pub columns: Arc<Vec<Vec<f64>>>,
}

/// The figure as the app draws it (R-406; R-467 D2): its viewport's size in physical pixels, the shown rect's placement
/// in it, the pixels the draw is clipped to (`[x₀, y₀, x₁, y₁)`, rows from the top, as egui-wgpu's scissor rounds the
/// clip rect), and the canvas background, the colour the window is cleared to, which a pixel that is not part of the
/// chart draws in a presentation view.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FigureView {
    /// The viewport's size, in pixels.
    pub size: [u32; 2],
    /// The shown rect's placement in the viewport.
    pub placement: Placement,
    /// The pixels the figure is drawn on.
    pub clip: [u32; 4],
    /// The canvas background, 8-bit sRGB.
    pub background: [u8; 3],
}

impl FigureView {
    /// The figure of `layout` at `pixels_per_point`, the egui layer `shown` or hidden, over `background`: the viewport
    /// the window, clipped to the figure's rect as it stands (`Layout::figure_rect`).
    pub fn of(layout: &Layout, shown: bool, pixels_per_point: f32, background: [u8; 3]) -> Self {
        let extend = engine::contract::view_ui::F3Fill::Extend;
        let drawn = layout.drawn(shown, extend, pixels_per_point);
        Self::of_drawn(layout, &drawn, pixels_per_point, background)
    }

    /// The figure of `layout` as `drawn` at `pixels_per_point`, over `background`: the viewport the window, clipped to
    /// `drawn`'s rect.
    pub fn of_drawn(
        layout: &Layout,
        drawn: &crate::layout::Drawn,
        pixels_per_point: f32,
        background: [u8; 3],
    ) -> Self {
        let px = |v: f32| (v * pixels_per_point).round().max(0.0) as u32;
        let window = layout.window;
        let [w, h] = [px(window.width()), px(window.height())];
        let clip = drawn.clip;
        let at = |v: f32, min: f32, max: u32| px(v - min).min(max);
        Self {
            size: [w, h],
            placement: drawn.placement,
            clip: [
                at(clip.min.x, window.min.x, w),
                at(clip.min.y, window.min.y, h),
                at(clip.max.x, window.min.x, w),
                at(clip.max.y, window.min.y, h),
            ],
            background,
        }
    }
}

/// The farthest apart two points of the hover line may be on the figure, in pixels.
pub const SMOOTH_PX: f64 = 2.0;

/// `x` rounded down to a power of two.
fn pow2_floor(x: f64) -> f64 {
    if x.is_finite() && x > 0.0 {
        f64::from_bits(x.to_bits() & (0xfff << 52))
    } else {
        x
    }
}

/// How far the view's refinement at rest has got: what a capture waits on before it writes an image.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Refinement {
    /// The level of the picture's grid (the tree's finest leaf), and the level the screen alone asks for.
    pub level: i32,
    pub screen_level: i32,
    /// A texel's size on screen, in physical pixels.
    pub texel_px: f64,
    /// The quads the tree's leaves show or ask for, and how many are held.
    pub quads: usize,
    pub held: usize,
    /// The jobs in flight.
    pub computing: usize,
    /// The adaptive tree has a leaf still to ask for or to resolve: a finer quad is due.
    pub can_refine: bool,
    /// Computing is cancelled or held, or quads failed: the picture will not complete by itself.
    pub halted: bool,
    pub failed: usize,
}

impl Refinement {
    /// Whether the view shows its finished field: every cell held, no job, no finer level due.
    pub fn settled(&self) -> bool {
        self.held == self.quads && self.computing == 0 && !self.can_refine
    }

    /// Why the view is not finished, or `None` where it is.
    pub fn unfinished(&self) -> Option<String> {
        (!self.settled()).then(|| {
            format!(
                "level {} with {} of {} quads held, {} computing, {:.1} px/texel{}",
                self.level,
                self.held,
                self.quads,
                self.computing,
                self.texel_px,
                if self.can_refine {
                    ", a finer level due"
                } else {
                    ""
                },
            )
        })
    }
}

/// The picture on the canvas: the grid of quads it is made of and the plane of the key they were computed under.
struct Drawn {
    plane: Plane,
    grid: Grid,
    /// The key the grid's quads are anchored under and their texels across: with a cell's address it names the quad
    /// the hover reads from the cache.
    anchored: Option<(SimConfig, usize)>,
    /// The landing the quads' records stand at ([`QuadKey::landing`]), `None` the horizon's: one for the whole picture.
    landing: Option<u32>,
    /// A field computed ahead and drawn as it is (the capture's): the hover reads it as one quad.
    opened: Option<Sampled>,
}

impl Drawn {
    /// `sim`'s view on the picture's plane, `None` where it is no pan and zoom of it.
    fn map(&self, sim: &SimConfig) -> Option<ViewMap> {
        match &self.anchored {
            Some((anchor, _)) => placed(anchor, sim),
            None if self.plane == sim.plane => Some(ViewMap::identity()),
            None => ViewMap::between(&self.plane, &sim.plane),
        }
    }
}

/// The sim key a field was computed under, and the field: what the hover traces.
struct Sampled {
    sim: SimConfig,
    field: Field,
}

/// The quads the view needs: the grid, and the cache keys of its cells under the anchor.
struct Wanted {
    /// Which anchor the keys are of: a count of the anchors the side has had.
    anchor: u64,
    grid: Grid,
    /// The texels across and up of each quad.
    n: usize,
    /// What the quads are computed by: the keys' source.
    source: KeySource,
    /// The landing the quads are asked for at: the playhead's, `None` the horizon's.
    landing: Option<u32>,
    /// The key of each quad the tree's leaves show or ask for.
    keys: HashMap<QuadAddress, QuadKey>,
    /// Those quads, nearest the view's centre first.
    order: Vec<QuadAddress>,
    /// The adaptive tree the picture is of.
    tree: adaptive::Tree,
    /// The deepest level the tree's policy allows: what its stops foreclose down to.
    deepest: i32,
}

impl Wanted {
    /// The baseline cover, the tree's roots, and its ancestor chain ([`engine::quadtree::pins`]).
    fn baseline(&self) -> Vec<QuadAddress> {
        let level = self.tree.nodes.iter().map(|n| n.address.level).min();
        let roots: Vec<QuadAddress> = self
            .tree
            .nodes
            .iter()
            .map(|n| n.address)
            .filter(|a| Some(a.level) == level)
            .collect();
        engine::quadtree::pins::baseline_chain(&roots)
    }

    /// The key of copy `copy` of the quad at `address` under `anchor`, its records at `landing`.
    fn key_at(
        &self,
        anchor: &SimConfig,
        address: QuadAddress,
        copy: u32,
        landing: Option<u32>,
    ) -> QuadKey {
        let quad = Quad { address, n: self.n };
        QuadKey::of_copy(anchor, &quad, self.source.clone(), copy).at_landing(landing)
    }
}

/// Pins what the view must not lose beside the quads it draws: the tree's quads at the playhead's landing with the
/// `cover` asked for in motion, and at that landing and the one shown the baseline cover and its ancestor chain. Don't
/// leave the quads asked for unpinned: the picture waits at the landing shown until every cell is in at the playhead's,
/// so quads that evicted each other here would never complete it. Nor the split quads above them: one evicted is a pending
/// root of its subtree again, and the picture falls back to it.
fn pin_view(
    cache: &mut QuadCache,
    w: &Wanted,
    cover: Option<&[QuadAddress]>,
    anchor: &SimConfig,
    show: Option<u32>,
    copies: u32,
) {
    let mut pin = |address: QuadAddress, landing: Option<u32>| {
        for k in 0..copies {
            cache.pin(&w.key_at(anchor, address, k, landing));
        }
    };
    for &address in w.order.iter().chain(cover.unwrap_or_default()) {
        pin(address, w.landing);
    }
    for node in &w.tree.nodes {
        pin(node.address, w.landing);
    }
    for address in w.baseline() {
        pin(address, w.landing);
        pin(address, show);
    }
}

/// Pins the coarsest quad held over the view, at the playhead's landing and the one shown: the baseline's chain ends just
/// above the view, so this one alone stands behind a pan or a zoom out to quads never computed or let go.
fn pin_coarsest(
    cache: &mut QuadCache,
    w: &Wanted,
    anchor: &SimConfig,
    show: Option<u32>,
    copies: u32,
) {
    let Some(&over) = w.baseline().last() else {
        return;
    };
    for landing in [w.landing, show] {
        let key = w.key_at(anchor, over, 0, landing);
        if let Some(address) = cache.coarsest_ancestor(&key) {
            for k in 0..copies {
                cache.pin(&w.key_at(anchor, address, k, landing));
            }
        }
    }
}

/// The planner's wanted quads of `addresses`, each with its `P_complexity`: the share of unresolved footprints over its
/// leaf in the quad it was split from, 0 for a quad no leaf shows.
fn planner_wanted(tree: &adaptive::Tree, addresses: &[QuadAddress]) -> Vec<planner::Wanted> {
    let complexity: HashMap<QuadAddress, f64> =
        tree.leaves.iter().map(|l| (l.from, l.complexity)).collect();
    addresses
        .iter()
        .map(|&address| planner::Wanted {
            address,
            complexity: complexity.get(&address).copied().unwrap_or(0.0),
        })
        .collect()
}

/// Whether any of the quad at `address` is in `view`.
fn sees(view: [f64; 4], address: QuadAddress) -> bool {
    let r = address.rect();
    r[0].max(view[0]) < r[2].min(view[2]) && r[1].max(view[1]) < r[3].min(view[3])
}

/// A scrub's re-integration: from the frame the playhead's landing moves under the same anchor until the frame the
/// view's quads have all reached it. Its reading is the share of the view's cells drawn at the playhead's landing, by
/// their own quad or an ancestor's: an ancestor counts, so the adaptive tree growing finer leaves, whose cells the
/// coarser quads stand in for, never lowers it.
#[derive(Debug, Default)]
struct Scrub {
    /// The anchor count and the landing last followed.
    followed: Option<(u64, Option<u32>)>,
    /// A re-integration is under way.
    live: bool,
    /// What [`EngineSide::refining`] reads: the share after the last frame, while one is under way or on the frame it
    /// ends.
    reading: Option<f64>,
}

impl Scrub {
    /// One frame: the anchor count, the landing wanted and the share of the view's cells at it. A move of the landing
    /// under the same anchor starts a re-integration, unless the view is already all there (a scrub back to landings
    /// held); a new anchor ends one, as its quads are a new picture and no scrub.
    fn frame(&mut self, anchor: u64, landing: Option<u32>, share: f64) {
        match self.followed.replace((anchor, landing)) {
            Some((a, l)) if a == anchor && l != landing => self.live = share < 1.0,
            Some((a, _)) if a != anchor => self.live = false,
            _ => {}
        }
        self.reading = self.live.then_some(share.clamp(0.0, 1.0));
        if share >= 1.0 {
            self.live = false;
        }
    }

    /// Ends the re-integration in hand: Cancel stops it, and a new anchor is no scrub.
    fn end(&mut self) {
        self.live = false;
        self.reading = None;
    }
}

/// `E + 1` planes, at most each of `caps` and at least one. Counted in `u64`: don't add in `usize`, which on a 32-bit
/// target (the browser's wasm32) can't hold `u32::MAX + 1`.
pub(crate) fn capped_planes(e: u32, caps: &[usize]) -> usize {
    let planes = caps
        .iter()
        .fold(u64::from(e) + 1, |p, &cap| p.min(cap as u64));
    planes.clamp(1, u64::from(u32::MAX)) as usize
}

/// `quads` nearest `centre` (a plane point) first: by the squared distance of each quad's centre, then coarser first,
/// then row, then column, so the order is the same for the same quads and centre.
fn centre_first(mut quads: Vec<QuadAddress>, centre: [f64; 2]) -> Vec<QuadAddress> {
    let distance = |a: &QuadAddress| {
        let r = a.rect();
        (0..2)
            .map(|k| (0.5 * (r[k] + r[k + 2]) - centre[k]).powi(2))
            .sum::<f64>()
    };
    quads.sort_by(|a, b| {
        distance(a)
            .total_cmp(&distance(b))
            .then(a.level.cmp(&b.level))
            .then(a.j.cmp(&b.j))
            .then(a.i.cmp(&b.i))
    });
    quads
}

/// The checkerboard's controls on the side.
#[cfg(test)]
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct CheckerControls {
    /// No colour is kept: every texel a landing behind is shaded from its record.
    pub keeps_no_colour: bool,
    /// The fill-in is never asked for: a step goes from one checkered half to the next, and a picture checkered at the
    /// playhead stays so.
    pub no_fill_in: bool,
    /// A playhead any number of landings ahead of the step is stepped to in halves, never caught up whole.
    pub no_catch_up: bool,
    /// The playhead's landing asked checkered on every frame it advances, a texel marching two landings on its turn: the
    /// schedule before the step took two frames.
    pub every_landing: bool,
    /// Every texel keeps its colour, a fresh one too.
    pub keeps_every_colour: bool,
    /// The setting is read as Permanent whatever it is.
    pub ignores_setting: bool,
    /// The camera is read as still whatever it does.
    pub still_camera: bool,
    /// An export neither turns the checkerboard off nor waits: the figure is whole for it at once.
    pub ignores_export: bool,
    /// The side's count of quads still to do reads copy 0 alone.
    pub counts_copy_zero_only: bool,
    /// In a gesture a cover quad held in either flavour is not asked again: its second half is never marched.
    pub cover_any_flavour: bool,
    /// In a gesture a cover quad's march is dropped once it is held.
    pub drops_cover_marches: bool,
    /// A copy the source refused still counts in a bundle's flavours.
    pub counts_refused_copies: bool,
    /// A Cancel halts at once, a checkered picture standing.
    pub halts_checkered: bool,
    /// Cancel's fill-in waits for the lag alone, a failed quad's fill-in awaited for ever.
    pub finishes_through_failure: bool,
    /// A picture with texels a landing behind is read for the contours as a whole one (`RealCanvas::contours_the_checker`).
    pub contours_the_checker: bool,
    /// A picture of a plane the view has left still counts as the one presented, its texels behind awaited.
    pub remembers_the_picture_left: bool,
}

/// Why a side has no GPU source: it was opened without one.
pub const NO_GPU_SOURCE: &str = "no GPU quad source in this build of the side";

/// The real engine's data contract and, when one is open, its canvas, which shows the field `engine::field` computes
/// for the sim key as it stands (`crate::real`), computed through the quad source where the side follows it, and
/// its stain's content, the store's graph through the real assembler (`crate::real::stain`). It has no time source and
/// no trace: no frame loop, no telemetry stream.
pub struct RealSide {
    store: StateStore,
    canvas: Option<Arc<crate::real::RealCanvas>>,
    stain: Mutex<crate::real::stain::Compiler>,
    /// What computes the quads when the sim key changes: the march on worker threads, or on this thread a share a
    /// frame where the build has none; none draws the one field the canvas holds.
    source: Option<Box<dyn QuadSource>>,
    /// The stand-in source and whether the quads come from it.
    stand_in: Option<Box<dyn QuadSource>>,
    use_stand_in: bool,
    /// The GPU's source, or why there is none, and whether the field's quads come from it: the Run window's switch.
    gpu: Result<Box<dyn QuadSource>, String>,
    use_gpu: bool,
    /// What marches the comparison's f32 runs: the survey on the canvas's device where its modules are built, else its
    /// lanes on the host; its worker is started on the first comparison asked for.
    rounds: Arc<dyn engine::inspector::gpu_trace::Rounds>,
    tracer: Option<engine::inspector::gpu_trace::TraceService>,
    /// Whether it runs comparisons: off where the build has no worker threads, as the service runs on one.
    compares: bool,
    /// The planner's knobs: the Run window's foveation and the source's limits.
    settings: Settings,
    /// The camera's gesture: while the view moves only a coarse cover is asked for.
    motion: Motion,
    motion_settings: MotionSettings,
    /// The frame's time, as the app last said; a side that is told none has no gestures.
    time: Option<f64>,
    /// Whether gestures are observed.
    gestures: bool,
    /// The cells to ask for in place of the view's own while a gesture lasts, and whether one does.
    cover: Option<Vec<QuadAddress>>,
    /// The jobs the source holds, and the quad each computes.
    flight: Vec<(JobId, QuadKey)>,
    /// The wanted quads in the last plan's priority order, and the quads it cancelled: what the overlay draws.
    rank: Vec<QuadAddress>,
    /// The planner's queue, held across frames and updated when the tree is decided again, never because the camera
    /// moved; checked against the planner's from-scratch rank after every update.
    frontier: Frontier,
    /// An update since the last check: the next plan checks.
    frontier_due: bool,
    frontier_readout: FrontierReadout,
    /// The tests' missed update: the frontier skips the update whose count this is.
    #[cfg(test)]
    frontier_skip: Option<u64>,
    #[cfg(test)]
    frontier_updates: u64,
    /// The tests' stale frontier: kept as it is when its check disagrees.
    #[cfg(test)]
    frontier_kept_stale: bool,
    /// The tests' pins on the quads drawn alone.
    #[cfg(test)]
    pins_only_draws: bool,
    /// Frames at rest whose queue was not the from-scratch rank's.
    #[cfg(test)]
    frontier_stale_frames: u64,
    /// The checkerboard's controls, and the checkered jobs asked for.
    #[cfg(test)]
    pub(crate) checker_controls: CheckerControls,
    #[cfg(test)]
    pub(crate) checkered_asks: u64,
    /// The texels classed kept, over every picture presented.
    #[cfg(test)]
    pub(crate) kept_texels: u64,
    /// The view's quad copies, every copy the picture resolves, not held whole at the last schedule: checkered or not
    /// held, a refused one aside.
    #[cfg(test)]
    pub(crate) copies_not_whole: usize,
    /// The landing and flavour of the jobs asked, in order, a run of one once: `true` checkered.
    #[cfg(test)]
    pub(crate) asked_flavours: Vec<(Option<u32>, bool)>,
    cancelled: Vec<QuadAddress>,
    /// The quad's texel resolution `N`, as the control last set it.
    quad_n: usize,
    /// The sim key the quad is computed under: the key as it stood when the quad was last anchored. A pan or a zoom of
    /// the view leaves it, and so the quad's samples, as they are; any other edit anchors a new quad on the view.
    anchor: Option<SimConfig>,
    /// How many anchors the side has had.
    anchors: u64,
    /// The picture the canvas draws and the plane it was computed against.
    drawn: Option<Drawn>,
    /// The computed quads kept for a key to come back to, by sim key, address and resolution.
    cache: QuadCache,
    /// The budget the quads are held to and the pressure on the cache.
    memory: memory::Memory,
    /// What the source marched since the frame before, as the last frame took it in.
    marched: MarchCount,
    /// The quads the view needs as of the last frame.
    wanted: Option<Wanted>,
    /// The quads a pass computed while the view held them: the overlay tells them from the ones the cache gave.
    computed: HashSet<QuadAddress>,
    /// The quads whose pass failed, which are not asked for again until the anchor or `N` changes or Recompute.
    failed: HashSet<QuadAddress>,
    /// The copies past 0 the source refused (a backend that marches centres alone), not asked for again while `failed`
    /// is kept. Their quads are drawn with copy 0 in their place, so they are no failure of the picture.
    refused_copies: HashSet<(QuadAddress, u32)>,
    /// Each drawn quad's footprint resolve, once all its copies are held, for the unresolved overlay.
    resolves: Resolves,
    /// Which quads have run out of f32 starts.
    floors: engine::deep::floor::Floors,
    /// The planner asks for `E` copies as told, past those the picture resolves: a control's.
    #[cfg(test)]
    unclamped_copies: bool,
    /// The most planes a picture's device holds, below the canvas's: a small device, the tests'.
    #[cfg(test)]
    device_planes: usize,
    /// The quads keyed on the sim key alone, the playhead ignored: a control's.
    #[cfg(test)]
    ignores_playhead: bool,
    /// The frame's quads were taken in by [`EngineSide::collect`]: the figure draws what the reading was of.
    collected: bool,
    /// [`EngineSide::collect`] does nothing: a control's.
    #[cfg(test)]
    uncollected: bool,
    #[cfg(test)]
    clock_fault: Option<ClockFault>,
    /// The view last followed.
    viewed: Option<SimConfig>,
    /// Where the picture the view has left stood on the figure, `[s₀, t₀, s₁, t₁]`.
    stood: Option<[f64; 4]>,
    #[cfg(test)]
    navigation_fault: Option<NavigationFault>,
    #[cfg(test)]
    drawn_from: Vec<QuadAddress>,
    /// The source told to keep only the marches a pass asks for: a control's.
    #[cfg(test)]
    keeps_the_asked_only: bool,
    /// The live tree begun afresh at every landing, the landing the last one grew at: a control's.
    #[cfg(test)]
    live_per_landing: Option<Option<Option<u32>>>,
    /// The picture is out of date: a quad arrived, left or was dropped, or the grid moved.
    dirty: bool,
    /// How many quads of the grid are not held and not failed: what is still to compute.
    queued: usize,
    /// Cancel was pressed: nothing is asked for until the grid moves or Recompute.
    halted: bool,
    /// Cancel was pressed on a picture a landing behind: its fill-in is asked, and the side halts once it is whole.
    finishing: bool,
    /// Whether the transport plays, as last told, and whether forward.
    playing: bool,
    playing_forward: bool,
    /// When the landing wanted was first asked for, and how long play waits for it to refine.
    since: Option<Instant>,
    play_wait: Duration,
    /// The anchor and the region of its plane the picture was last drawn for.
    pictured: Option<(u64, [f64; 4])>,
    /// Recompute was pressed: the next request restarts the job for a key the same as the last's.
    restart: bool,
    /// The device prompt is up: no job starts or steps ([`EngineSide::hold_compute`]).
    held: bool,
    /// Why the field of the current key was not computed: the message the app shows where the figure would be. Gone
    /// where a new job starts or a frame of the key is drawn: a failure of an older key is never shown.
    failure: Option<String>,
    /// The trajectory of the pixel under the cursor.
    hover: crate::real::hover::HoverTracer,
    /// The pinned and kept orbits' runs.
    orbits: crate::real::orbits::OrbitTraces,
    /// The span of the view the figure shows and its size in pixels, as last told: what the line is smoothed to.
    span: [f64; 4],
    /// Whether the egui layer is shown: the quads cover `[0, 1]²` then, else `span`.
    layer_shown: bool,
    figure_px: [f64; 2],
    /// The figure's pixels the legend counts, as the app last told them.
    counted: Option<crate::real::legend::Counted>,
    /// The level of the grid's cells, as last chosen from the view's size on screen; kept so the choice has hysteresis,
    /// and forgotten when a new anchor starts ([`Self::anchored`]).
    level: Option<i32>,
    /// Whether the adaptive tree grows below the view's cover: the app's Run window sets it; a side nothing sets it on
    /// keeps the cover's quads.
    refining: bool,
    /// `MAX_REL_DEPTH` and the screen floor's rule, the tree's knobs.
    max_rel_depth: u32,
    floor: adaptive::Floor,
    /// The live tree, held across the playhead's landings, and the anchor count, `N`, source and planes it grew under:
    /// a change of any is another tree.
    live: adaptive::live::Live,
    live_under: Option<(u64, usize, KeySource, u32, u32, adaptive::Floor, bool)>,
    /// The scrub's re-integration and its reading.
    scrub: Scrub,
    /// The anchor count and landing of the picture drawn, and the landing of the last quad delivered for the anchor.
    shown: Option<(u64, Option<u32>)>,
    delivered: Option<(u64, Option<u32>)>,
    /// The rectangle of the plane the view covered at the last frame.
    covered: [f64; 4],
    /// The wall clock Time's clock reads while playing.
    clock: WallClock,
    /// The last pinned IC marched, by the keys it is asked for by (as it was picked, and by its start), its trace, and
    /// how many marches there have been.
    pinned: Option<(Vec<engine::hover::HoverKey>, engine::hover::Trace)>,
    ic_marches: u64,
    /// The playhead's `t` at the last frame: a frame whose playhead moved forward from it is one the playhead advances.
    last_t: Option<f64>,
    /// The setting checkers this frame (`engine::checkerboard::checkers`): the side steps its landings in halves.
    stepping: bool,
    /// The landing the side steps to while stepping, and whether it stands at its first half: `(k, true)` asks the
    /// live set checkered at `k`, its phase texels marched from `k − 1`; `(k, false)` asks it whole at `k`, the other
    /// half marched the one landing. `None` while not stepping: the playhead's landing is asked whole.
    step: Option<(u32, bool)>,
    /// This frame asks the live set checkered: the first half of a step.
    checkering: bool,
    /// The step stands short of the playhead's landing, or at its first half.
    step_short: bool,
    /// The landing and flavour last asked, and how many times what is asked has changed: one a schedule step, a half
    /// of a landing while checkering and a whole landing off.
    last_ask: Option<(Option<u32>, bool)>,
    asks: u64,
    /// The half last scheduled, `(k, first)` as in `step`, and whether every quad it asked is held in its flavour.
    half: Option<(u32, bool, bool)>,
    /// An export waits for a whole picture: the checkerboard is off until it is taken.
    exporting: bool,
    /// The last frame was followed with `exporting` set.
    export_followed: bool,
    /// The picture last presented, and how many have been: what the next keeps colours of.
    presented: Option<crate::real::held::Presented>,
    serials: u64,
    /// The last whole picture presented: its serial, and the anchor count, grid and `N` its cells are of.
    whole_picture: Option<(u64, (u64, Grid, usize))>,
}

/// How long play waits on a landing whose quads cover the view for them to refine, before it draws what has come and
/// moves on: a machine that refines a landing within it plays the figure as it is at rest, a slower one plays the cover
/// and keeps moving.
///
/// The plan is unclear here; chose a quarter of a second because four landings a second still read as motion, and a view
/// refined on the CPU takes seconds a landing.
pub const PLAY_WAIT: Duration = Duration::from_millis(250);

/// Pins every quad `draws` reads, its copies below `copies` with it, after releasing the rest; `key` names a quad's copy.
fn lease(
    cache: &mut QuadCache,
    draws: &[draw::Draw],
    copies: u32,
    key: &dyn Fn(QuadAddress, u32) -> QuadKey,
) {
    draw::pin_draws(draws, cache, &|a| key(a, 0));
    for d in draws {
        for k in 1..copies {
            cache.pin(&key(d.from, k));
        }
    }
}

/// A wrong way to follow a gesture: a control's.
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NavigationFault {
    /// Every view that is not the anchor's own is anchored on itself, a pan's too.
    AnchoredOnTheView,
    /// A view off the anchor's plane is anchored on itself, though quads of its plane are held.
    HeldPlanesUnread,
    /// A picture of a plane the view has left stays up as the view's own.
    PictureStays,
    /// A picture of a plane the view has left is taken down, and the figure is blank.
    PictureTakenDown,
    /// Cancel leaves a picture of a plane the view has left up, though no quad is to come.
    CancelKeepsThePicture,
    /// The stain is told the ranges measured over a picture of a plane the view has left.
    StainReadsThePictureLeft,
    /// The Stain page is given no canvas while a picture of a plane the view has left is up.
    NoPreviewOfThePictureLeft,
}

/// What a control's side tells the playback clock wrong.
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ClockFault {
    /// The figure is always at the playhead.
    Unwaited,
    /// The view has never latched.
    LatchUnread,
    /// The picture shown keeps its leases while the next landing comes in.
    OldLeases,
    /// A picture with half its texels a landing behind is the landing's whole.
    HalfUnread,
}

impl RealSide {
    /// The sample at `at` of the pinned IC of `key`. It blocks for the marches, so the trace is kept: the same IC under
    /// the same key is read again at the playhead with no march. Don't march again when only the playhead moved: playing
    /// moves it every frame.
    fn pinned_sample(&mut self, key: engine::hover::HoverKey, at: [f64; 2]) -> Option<Sample> {
        let (t, horizon) = (self.store.render().playhead.t, self.store.sim().horizon.t);
        let read = |trace| engine::hover::sample::of(trace, at, t, horizon);
        if let Some((_, trace)) = self.pinned.as_ref().filter(|(k, _)| k.contains(&key)) {
            return Some(read(trace));
        }
        self.ic_marches += 1;
        let trace = engine::hover::trace(&key, &|| false).ok()?;
        let sample = read(&trace);
        let mut keys = vec![key];
        // The figure draws this run, asked for by its start.
        if let Ok(orbit) = engine::hover::orbit_key(self.store.sim(), &sample.start) {
            self.orbits.hold(orbit.clone(), Some(trace.clone()));
            keys.push(orbit);
        }
        self.pinned = Some((keys, trace));
        Some(sample)
    }

    /// The real engine's state store over the explicit initial state, with no canvas and so no figure.
    pub fn new(sim: SimConfig, render: RenderState) -> Self {
        Self {
            store: StateStore::new(sim, render),
            canvas: None,
            stain: Mutex::default(),
            source: None,
            stand_in: None,
            use_stand_in: false,
            gpu: Err(NO_GPU_SOURCE.to_owned()),
            use_gpu: false,
            rounds: Arc::new(engine::inspector::gpu_trace::OnHost),
            tracer: None,
            compares: !cfg!(target_arch = "wasm32"),
            settings: Settings {
                max_drop: 0,
                ..Settings::default()
            },
            motion: Motion::new(MotionSettings::default()),
            motion_settings: MotionSettings::default(),
            time: None,
            gestures: true,
            cover: None,
            flight: Vec::new(),
            rank: Vec::new(),
            frontier: Frontier::new(),
            frontier_due: false,
            frontier_readout: FrontierReadout::default(),
            #[cfg(test)]
            frontier_skip: None,
            #[cfg(test)]
            frontier_updates: 0,
            #[cfg(test)]
            frontier_kept_stale: false,
            #[cfg(test)]
            pins_only_draws: false,
            #[cfg(test)]
            frontier_stale_frames: 0,
            #[cfg(test)]
            checker_controls: CheckerControls::default(),
            #[cfg(test)]
            checkered_asks: 0,
            #[cfg(test)]
            kept_texels: 0,
            #[cfg(test)]
            copies_not_whole: 0,
            #[cfg(test)]
            asked_flavours: Vec::new(),
            cancelled: Vec::new(),
            quad_n: crate::real::QUAD_N,
            anchor: None,
            anchors: 0,
            drawn: None,
            cache: QuadCache::default(),
            memory: memory::Memory::default(),
            marched: MarchCount::default(),
            wanted: None,
            computed: HashSet::new(),
            failed: HashSet::new(),
            refused_copies: HashSet::new(),
            resolves: Resolves::default(),
            floors: Default::default(),
            #[cfg(test)]
            unclamped_copies: false,
            #[cfg(test)]
            device_planes: usize::MAX,
            #[cfg(test)]
            ignores_playhead: false,
            collected: false,
            #[cfg(test)]
            uncollected: false,
            #[cfg(test)]
            clock_fault: None,
            viewed: None,
            stood: None,
            #[cfg(test)]
            navigation_fault: None,
            #[cfg(test)]
            drawn_from: Vec::new(),
            #[cfg(test)]
            keeps_the_asked_only: false,
            #[cfg(test)]
            live_per_landing: None,
            dirty: false,
            queued: 0,
            halted: false,
            finishing: false,
            playing: false,
            playing_forward: false,
            since: None,
            play_wait: PLAY_WAIT,
            pictured: None,
            restart: false,
            held: false,
            clock: WallClock::running(),
            pinned: None,
            ic_marches: 0,
            last_t: None,
            stepping: false,
            step: None,
            checkering: false,
            step_short: false,
            last_ask: None,
            asks: 0,
            half: None,
            exporting: false,
            export_followed: false,
            presented: None,
            serials: 0,
            whole_picture: None,
            failure: None,
            hover: crate::real::hover::HoverTracer::new(false),
            orbits: Default::default(),
            span: [0.0, 0.0, 1.0, 1.0],
            layer_shown: false,
            figure_px: [1000.0, 1000.0],
            counted: None,
            level: None,
            refining: false,
            max_rel_depth: crate::windows::quality::tier_settings(
                crate::windows::quality::AUTO_TIER,
            )
            .max_rel_depth,
            floor: crate::real::FLOOR,
            live: adaptive::live::Live::new(),
            live_under: None,
            scrub: Scrub::default(),
            shown: None,
            delivered: None,
            covered: [0.0, 0.0, 1.0, 1.0],
        }
    }

    /// The real engine's state store over the explicit initial state, drawing through `canvas`.
    pub fn with_canvas(
        sim: SimConfig,
        render: RenderState,
        canvas: Arc<crate::real::RealCanvas>,
    ) -> Self {
        // The field the canvas opens on is a root quad of the start key's plane.
        let drawn = Drawn {
            plane: sim.plane.clone(),
            grid: Grid::covering([0.0, 0.0, 1.0, 1.0], crate::real::quadtree::START_LEVEL, 1),
            anchored: None,
            landing: None,
            opened: None,
        };
        Self {
            store: StateStore::new(sim, render),
            canvas: Some(canvas),
            stain: Mutex::default(),
            source: None,
            stand_in: None,
            use_stand_in: false,
            gpu: Err(NO_GPU_SOURCE.to_owned()),
            use_gpu: false,
            rounds: Arc::new(engine::inspector::gpu_trace::OnHost),
            tracer: None,
            compares: !cfg!(target_arch = "wasm32"),
            settings: Settings {
                max_drop: 0,
                ..Settings::default()
            },
            motion: Motion::new(MotionSettings::default()),
            motion_settings: MotionSettings::default(),
            time: None,
            gestures: true,
            cover: None,
            flight: Vec::new(),
            rank: Vec::new(),
            frontier: Frontier::new(),
            frontier_due: false,
            frontier_readout: FrontierReadout::default(),
            #[cfg(test)]
            frontier_skip: None,
            #[cfg(test)]
            frontier_updates: 0,
            #[cfg(test)]
            frontier_kept_stale: false,
            #[cfg(test)]
            pins_only_draws: false,
            #[cfg(test)]
            frontier_stale_frames: 0,
            #[cfg(test)]
            checker_controls: CheckerControls::default(),
            #[cfg(test)]
            checkered_asks: 0,
            #[cfg(test)]
            kept_texels: 0,
            #[cfg(test)]
            copies_not_whole: 0,
            #[cfg(test)]
            asked_flavours: Vec::new(),
            cancelled: Vec::new(),
            quad_n: crate::real::QUAD_N,
            anchor: None,
            anchors: 0,
            drawn: Some(drawn),
            cache: QuadCache::default(),
            memory: memory::Memory::default(),
            marched: MarchCount::default(),
            wanted: None,
            computed: HashSet::new(),
            failed: HashSet::new(),
            refused_copies: HashSet::new(),
            resolves: Resolves::default(),
            floors: Default::default(),
            #[cfg(test)]
            unclamped_copies: false,
            #[cfg(test)]
            device_planes: usize::MAX,
            #[cfg(test)]
            ignores_playhead: false,
            collected: false,
            #[cfg(test)]
            uncollected: false,
            #[cfg(test)]
            clock_fault: None,
            viewed: None,
            stood: None,
            #[cfg(test)]
            navigation_fault: None,
            #[cfg(test)]
            drawn_from: Vec::new(),
            #[cfg(test)]
            keeps_the_asked_only: false,
            #[cfg(test)]
            live_per_landing: None,
            dirty: false,
            queued: 0,
            halted: false,
            finishing: false,
            playing: false,
            playing_forward: false,
            since: None,
            play_wait: PLAY_WAIT,
            pictured: None,
            restart: false,
            held: false,
            clock: WallClock::running(),
            pinned: None,
            ic_marches: 0,
            last_t: None,
            stepping: false,
            step: None,
            checkering: false,
            step_short: false,
            last_ask: None,
            asks: 0,
            half: None,
            exporting: false,
            export_followed: false,
            presented: None,
            serials: 0,
            whole_picture: None,
            failure: None,
            hover: crate::real::hover::HoverTracer::new(false),
            orbits: Default::default(),
            span: [0.0, 0.0, 1.0, 1.0],
            layer_shown: false,
            figure_px: [1000.0, 1000.0],
            counted: None,
            level: None,
            refining: false,
            max_rel_depth: crate::windows::quality::tier_settings(
                crate::windows::quality::AUTO_TIER,
            )
            .max_rel_depth,
            floor: crate::real::FLOOR,
            live: adaptive::live::Live::new(),
            live_under: None,
            scrub: Scrub::default(),
            shown: None,
            delivered: None,
            covered: [0.0, 0.0, 1.0, 1.0],
        }
    }

    /// The side as drawing `field`, computed under `sim` (a quad's sim key): what a side opened on a field computed
    /// ahead, as the capture's, traces the hover from.
    pub fn drawing(mut self, sim: SimConfig, field: Field) -> Self {
        let plane = sim.plane.clone();
        let drawn = self.drawn.get_or_insert(Drawn {
            plane,
            grid: Grid::covering([0.0, 0.0, 1.0, 1.0], crate::real::quadtree::START_LEVEL, 1),
            anchored: None,
            landing: None,
            opened: None,
        });
        drawn.opened = Some(Sampled { sim, field });
        self
    }

    /// The side following the sim key through `source`: each frame the planner chooses the quads to ask it for, and
    /// the side draws what comes back.
    pub fn following(mut self, source: impl QuadSource + 'static) -> Self {
        self.source = Some(Box::new(source));
        if !self.use_stand_in {
            self.settings.source = self.real_source();
        }
        self
    }

    /// The side with the GPU's quad source beside the CPU's, or why there is none: the Run window's switch chooses.
    pub fn with_gpu(mut self, gpu: Result<impl QuadSource + 'static, String>) -> Self {
        self.gpu = gpu.map(|g| Box::new(g) as Box<dyn QuadSource>);
        self
    }

    /// The side with the comparison's f32 runs marched by `rounds`.
    pub fn with_rounds(mut self, rounds: Arc<dyn engine::inspector::gpu_trace::Rounds>) -> Self {
        self.rounds = rounds;
        self.tracer = None;
        self
    }

    /// Switches the field's quads between the CPU's source and the GPU's. Their keys differ by device, so a switch
    /// draws the other device's quads, computing those it lacks, and never draws one device's quad for the other; each
    /// keeps its quads in the cache. With no GPU source the quads stay the CPU's.
    pub fn set_gpu(&mut self, on: bool) {
        let on = on && self.gpu.is_ok();
        if on == self.use_gpu {
            return;
        }
        if !self.use_stand_in {
            self.cancel_flight();
        }
        // The device switched off keeps no marches: both devices' would hold twice the budget's share.
        let idle = if on {
            self.source.as_mut()
        } else {
            self.gpu.as_mut().ok()
        };
        if let Some(idle) = idle {
            idle.keep(&[]);
        }
        self.use_gpu = on;
        if !self.use_stand_in {
            self.settings.source = self.real_source();
            self.halted = false;
            self.finishing = false;
            self.dirty = true;
        }
    }

    /// The key source of the field's quads: the device the side's source computes on, the CPU where it follows none (the
    /// field it was opened on is the CPU's).
    fn real_source(&self) -> KeySource {
        KeySource::Real(self.real_source_device())
    }

    fn real_source_device(&self) -> Device {
        self.real_quads_ref().map_or(Device::Cpu, |s| s.device())
    }

    /// The field's source as the switch stands: the GPU's or the CPU's.
    fn real_quads_ref(&self) -> Option<&dyn QuadSource> {
        match (&self.gpu, self.use_gpu) {
            (Ok(gpu), true) => Some(gpu.as_ref()),
            _ => self.source.as_deref(),
        }
    }

    /// The sources of the quads the cache holds, least recently used first.
    #[cfg(test)]
    pub(crate) fn cache_sources(&self) -> Vec<KeySource> {
        self.cache.keys().map(|k| k.source.clone()).collect()
    }

    /// The sources of the keys the view's quads are drawn from, and whether the cache holds each.
    #[cfg(test)]
    pub(crate) fn wanted_sources(&self) -> Vec<(KeySource, bool)> {
        self.wanted.as_ref().map_or_else(Vec::new, |w| {
            w.keys
                .values()
                .map(|k| (k.source.clone(), self.cache.contains(k)))
                .collect()
        })
    }

    /// The side running no CPU / GPU comparison, for a build with no worker threads: the comparison's service runs on
    /// one, and its four marches inline would stall the page's one thread. `compare` answers `false`.
    pub fn without_comparisons(mut self) -> Self {
        self.compares = false;
        self
    }

    /// The side tracing the hover on this thread, for a build with no worker threads.
    pub fn tracing_hover_inline(mut self) -> Self {
        self.hover = crate::real::hover::HoverTracer::new(true);
        self
    }

    /// How many marches [`EngineSide::compute_ic`] has run.
    pub fn ic_marches(&self) -> u64 {
        self.ic_marches
    }

    /// Holds the clock Time reads, so playing moves no playhead: capture mode's, so every capture is the same.
    pub fn hold_clock(&mut self) {
        self.clock = WallClock::held();
    }

    /// The side drawing quads of hash colour after counted delays instead of the field: the planner, the queue and
    /// the compositor shown without the march.
    pub fn standing_in(mut self) -> Self {
        self.set_stand_in(true);
        self
    }

    /// Switches the quads' source between the field and the stand-in. The two never share a cache entry (their keys
    /// differ), so a switch draws the other's quads and keeps this one's.
    pub fn set_stand_in(&mut self, on: bool) {
        if on == self.use_stand_in {
            return;
        }
        self.cancel_flight();
        self.use_stand_in = on;
        if on && self.stand_in.is_none() {
            self.stand_in = Some(Box::new(StandIn::new(2, 6)));
        }
        self.settings.source = if on {
            KeySource::StandIn
        } else {
            self.real_source()
        };
        self.halted = false;
        self.finishing = false;
        self.dirty = true;
    }

    /// The source the quads come from, to read.
    fn quads_ref(&self) -> Option<&dyn QuadSource> {
        if self.use_stand_in {
            self.stand_in.as_deref()
        } else {
            self.real_quads_ref()
        }
    }

    /// The source the quads come from.
    fn quads(&mut self) -> Option<&mut (dyn QuadSource + 'static)> {
        if self.use_stand_in {
            self.stand_in.as_deref_mut()
        } else if let (Ok(gpu), true) = (&mut self.gpu, self.use_gpu) {
            Some(gpu.as_mut())
        } else {
            self.source.as_deref_mut()
        }
    }

    /// Drops every job in flight.
    fn cancel_flight(&mut self) {
        let jobs: Vec<JobId> = self.flight.drain(..).map(|(job, _)| job).collect();
        if let Some(quads) = self.quads() {
            for job in jobs {
                quads.cancel(job);
            }
        }
    }

    /// The sim key the quads are computed under for the view `sim`: the anchor kept while `sim` is a pan and a zoom of
    /// it, else `sim` on the plane [`anchor`] picks from the anchor and the quads held, anchoring new quads.
    /// Don't key the quads on the view: a pan would recompute samples that did not change. Nor on the lock or the slice
    /// frame, which the field reads nothing of (`engine::lock::kernel_chart`): a lock and an unlock, or a slice normal
    /// picked, would recompute the whole picture they leave where it is.
    fn anchored(&mut self, sim: &SimConfig, reanchor: bool) -> SimConfig {
        #[cfg(test)]
        let reanchor = reanchor
            || (self.navigation_fault == Some(NavigationFault::AnchoredOnTheView)
                && self.anchor.as_ref().is_some_and(|a| a.plane != sim.plane));
        // Kept across an edit of a field the march never reads (`SimConfig::keyed`); the anchor takes the quality group,
        // whose `tau` the resolves read.
        let kept = self
            .anchor
            .as_mut()
            .filter(|a| !reanchor && in_plane(a, sim));
        match kept {
            Some(anchor) => {
                anchor.quality = sim.quality.clone();
                anchor.clone()
            }
            None => {
                let held = self.cache.keys().map(|k| k.sim.config());
                let next = anchor(self.anchor.as_ref(), held, sim);
                #[cfg(test)]
                let next = match self.navigation_fault {
                    Some(
                        NavigationFault::AnchoredOnTheView | NavigationFault::HeldPlanesUnread,
                    ) => sim.clone(),
                    _ => next,
                };
                // The level is the frame's: kept with it, so a horizon left and come back to is shown at the level held.
                if self.anchor.as_ref().is_none_or(|a| a.plane != next.plane) {
                    self.level = None;
                }
                self.anchor = Some(next.clone());
                self.anchors += 1;
                next
            }
        }
    }

    /// Leaves a picture of another plane or another chart: it stays on the canvas where it stood, blurred, until the new
    /// anchor's first quads land, and nothing is read off it, the side drawing no quad meanwhile. A picture of the
    /// view's own plane at another setting is still the view's.
    ///
    /// Don't draw it sharp: it would read as the new plane. Don't take it down: a drag changes the plane every frame, so
    /// no quad of it lands and the figure would be blank until the drag ends.
    fn leave_picture(&mut self, view: &SimConfig) {
        let viewed = self.viewed.replace(view.clone());
        let Some(drawn) = &self.drawn else { return };
        if self.view_map(drawn).is_some() {
            return;
        }
        let stood = viewed.and_then(|v| Some(drawn.map(&v)?.rect_in_view(drawn.grid.rect())));
        #[cfg(test)]
        if self.navigation_fault == Some(NavigationFault::PictureStays) {
            return;
        }
        self.drawn = None;
        self.dirty = true;
        // Its texels a landing behind are no work to come: don't keep it as the picture presented, or Cancel waits for
        // the fill-in of a plane that is gone and an export for a whole picture.
        #[cfg(test)]
        let forget = !self.checker_controls.remembers_the_picture_left;
        #[cfg(not(test))]
        let forget = true;
        if forget {
            self.presented = None;
        }
        #[cfg(test)]
        let stood =
            stood.filter(|_| self.navigation_fault != Some(NavigationFault::PictureTakenDown));
        self.stood = stood;
        match (&self.canvas, stood) {
            (Some(canvas), Some(_)) => canvas.set_stale(),
            _ => self.take_down(),
        }
    }

    /// The canvas as it opens, no quad computed.
    fn take_down(&self) {
        if let Some(canvas) = &self.canvas {
            canvas.set_payload(crate::real::blank());
        }
    }

    /// The texels across and up of a quad: the control's, or the largest below it of which the canvas can draw a view and
    /// the memory cap hold one.
    fn quad_n(&self) -> usize {
        let max = self.canvas.as_ref().map_or(usize::MAX, |c| c.max_samples());
        let drawn = max / engine::memory::budget::least_leaves();
        self.n_within(crate::real::quad_resolution(self.quad_n, drawn))
    }

    /// Plans the quads to ask the source for, then draws the quads held. One planner for every source: the threaded
    /// march, the stepped march and the stand-in differ only behind the seam.
    ///
    /// The view's rectangle of the anchor's plane is covered by a grid of cells ([`Grid`]), the roots of the adaptive
    /// tree ([`adaptive::tree`]): each quad held is decided from its footprints and the camera, a split one's children
    /// in turn, and the tree's leaves are what the picture shows and the planner asks for (the most complex first). A
    /// job finishes while the view still wants its quad and is cancelled for the next when it does not.
    fn follow(&mut self) {
        self.export_followed = self.exporting;
        if self.held {
            return;
        }
        let restart = std::mem::take(&mut self.restart);
        let view = self.store.sim().clone();
        self.follow_budget(self.quad_n());
        let n = self.quad_n();
        self.follow_budget(n);
        let anchor = self.anchored(&view, restart);
        self.leave_picture(&view);
        // The figure follows the playhead: the quads are asked for, and the tree decided, at its landing. A quad at
        // another landing is another key, so a scrub grows the tree afresh from the cover. While the setting checkers,
        // the side steps towards it a half landing a frame instead ([`RealSide::step_to`]).
        let playhead = self.playhead_landing(&anchor);
        let t = self.store.render().playhead.t;
        // The camera's motion is last frame's cover: this frame's is decided after the tree.
        let moment = engine::checkerboard::Moment {
            // Playing forward advances on every frame, those the clock holds the playhead on while a landing comes in
            // too: else only the frame it moves on would checker.
            advancing: self.last_t.replace(t).is_some_and(|last| t > last) || self.playing_forward,
            camera_moving: self.cover.is_some(),
            exporting: self.exporting,
        };
        #[cfg(test)]
        let moment = engine::checkerboard::Moment {
            camera_moving: moment.camera_moving && !self.checker_controls.still_camera,
            ..moment
        };
        let setting = anchor.quality.checkerboard;
        #[cfg(test)]
        let setting = match self.checker_controls.ignores_setting {
            true => engine::contract::sim_config::Checkerboard::Permanent,
            false => setting,
        };
        let checkers = self.quads_ref().is_some_and(|q| q.checkers());
        self.stepping = engine::checkerboard::checkers(setting, moment) && checkers;
        let landing = self.step_to(playhead);
        #[cfg(test)]
        if self.checker_controls.every_landing {
            self.step = None;
            self.step_short = false;
            self.checkering = self.stepping;
        }
        #[cfg(test)]
        let landing = if self.checker_controls.every_landing {
            playhead
        } else {
            landing
        };
        #[cfg(test)]
        if self.checker_controls.no_fill_in && checkers {
            self.checkering |=
                !moment.exporting && setting != engine::contract::sim_config::Checkerboard::Off;
        }
        let map = placed(&anchor, &view).unwrap_or(ViewMap::identity());
        let covered = if self.layer_shown {
            [0.0, 0.0, 1.0, 1.0]
        } else {
            self.span
        };
        let rect = crate::real::quadtree::span_rect(&map, covered);
        // Each quad is held and drawn as `E + 1` planes: the cache and the canvas's buffers hold a grid that much
        // smaller.
        let planes = self.planes();
        let budget = self.leaves_within(n) * engine::quadtree::cache::quad_bytes(n);
        let samples = self.canvas.as_ref().map_or(usize::MAX, |c| c.max_samples()) / planes;
        let max = crate::real::quadtree::max_quads(n, budget, samples);
        let screen_level = engine::quadtree::level_for(
            crate::real::quadtree::root_px(rect, self.figure_px),
            crate::real::quadtree::quad_band(self.figure_px),
            self.level,
        );
        self.level = Some(screen_level);
        self.covered = rect;
        if restart {
            self.recompute_quads();
        }
        self.floors.under(&anchor, n);
        let level = self.floors.level(rect, screen_level);
        // The roots are the level whose grid holds the whole view within `max`, not the screen's own: a view needing
        // more cells than `max` would leave its margin blank.
        let level = crate::real::quadtree::level_within(rect, level, max);
        let cover = Grid::covering(rect, level, max);
        // Taken in once a frame: a quad arriving after `collect` waits for the next frame, so the figure never runs
        // ahead of the reading the panels drew.
        if !std::mem::take(&mut self.collected) {
            self.deliver();
        }
        #[cfg(test)]
        self.count_pins_lost();
        let (tree, deepest) = self.grow(&anchor, &cover, n, rect, landing);
        let finest = tree.finest().unwrap_or(level).max(level);
        let grid = Grid::covering(rect, finest, max.max(self.refine_cap(n)));
        let centre = map.view_to_plane([0.5, 0.5]);
        self.want(&anchor, grid, n, centre, (tree, landing), deepest);
        // In a gesture the view's own quads are not asked for: a coarse cover of where it is heading is, so what a
        // frame queues is never behind quads the next frame throws away.
        let gesture = self
            .time
            .filter(|_| self.gestures)
            .map(|time| self.motion.observe(time, rect));
        self.cover = gesture.filter(|g| g.moving).map(|g| {
            let ahead = motion::prefetch_rect(
                rect,
                g.velocity,
                self.motion_settings.lookahead,
                self.motion_settings.reach,
            );
            let coarse = level
                .saturating_sub(self.motion_settings.cover_offset)
                .max(-QuadAddress::deepest());
            Grid::covering(ahead, coarse, max).cells()
        });
        let pointer = self.store.render().hover.at.map(|at| map.view_to_plane(at));
        if self.last_ask.replace((landing, self.checkering)) != Some((landing, self.checkering)) {
            self.asks += 1;
        }
        self.schedule(&anchor, rect, pointer);
        self.show_quads(&anchor);
        self.finish_halt();
        self.relieve();
        let share = self.landed_share(&anchor, landing);
        self.scrub.frame(self.anchors, landing, share);
        if self.halted || self.held {
            self.scrub.end();
        }
        self.follow_hover();
    }

    /// The adaptive tree of the view over `cover`'s cells at `landing`, and the deepest level its policy allows: each
    /// quad decided from what the cache holds of it. A quad whose copies are all held is resolved and the tree grown
    /// again, so a frame takes the tree as deep as its held quads allow.
    fn grow(
        &mut self,
        anchor: &SimConfig,
        cover: &Grid,
        n: usize,
        rect: [f64; 4],
        landing: Option<u32>,
    ) -> (adaptive::Tree, i32) {
        let camera = adaptive::Camera {
            view: rect,
            root_px: crate::real::quadtree::root_px(rect, self.figure_px),
        };
        // The finest level whose grid the picture holds: past it a split is `BudgetExhausted`. With the tree off, the
        // cover's own.
        let cap = self.refine_cap(n).max(cover.len());
        let mut budget_level = cover.level;
        while self.refining
            && budget_level < QuadAddress::deepest()
            && Grid::covering(rect, budget_level + 1, usize::MAX).len() <= cap
        {
            budget_level += 1;
        }
        let policy = adaptive::Policy {
            grain: crate::real::DECISION_GRAIN,
            max_rel_depth: self.max_rel_depth,
            floor: self.floor,
            budget_level: Some(budget_level),
            alpha_lo: adaptive::Policy::alpha_lo(),
            third_scale: true,
            integration_floor: true,
            balance: true,
            grows: self.memory.grows(),
        };
        let source = self.settings.source.clone();
        let planes = self.planes() as u32;
        let repeats = engine::quadtree::repeat::Repeats::of_sim(anchor);
        let key = |address: QuadAddress, copy: u32| {
            QuadKey::of_copy(anchor, &Quad { address, n }, source.clone(), copy).at_landing(landing)
        };
        self.resolves.under(anchor, n, planes, landing);
        let cells = cover.cells();
        // The live tree outlives a move of the playhead: a quad it holds that is not yet held at the new landing hides
        // the quads under it until it lands, and a merge memory waits with it.
        // A change of the policy's knobs begins the tree again: a merge memory read under the old depth cap would hold
        // a parent the new one splits.
        let under = (
            self.anchors,
            n,
            source.clone(),
            planes,
            self.max_rel_depth,
            self.floor,
            self.refining,
        );
        #[cfg(test)]
        if let Some(last) = self.live_per_landing.as_mut() {
            if *last != Some(landing) {
                *last = Some(landing);
                self.live_under = None;
            }
        }
        if self.live_under.as_ref() != Some(&under) {
            self.live = adaptive::live::Live::new();
            self.live_under = Some(under);
        }
        let mut live = std::mem::take(&mut self.live);
        let mut remembered;
        loop {
            let tree = {
                // Don't read a resolve before the plane count: one plane resolves with nothing unresolved, a quad
                // the camera must decide. A quad already resolved is decided whether or not it is still cached.
                let held = |address: QuadAddress| {
                    let k0 = key(address, 0);
                    // Below the screen floor the footprints decide, and read repeats themselves.
                    let taken =
                        self.cache.contains(&k0) || self.resolves.quads.contains_key(&address);
                    if taken && camera.texel_px(address.level, n) > 1.0 && self.floors.at(address) {
                        return adaptive::Held::F32Floor;
                    }
                    if planes > 1 {
                        if let Some(r) = self.resolves.quads.get(&address) {
                            return adaptive::Held::Resolved(r);
                        }
                    }
                    let Some(body) = self.cache.peek(&k0) else {
                        return adaptive::Held::Not;
                    };
                    let refused =
                        (1..planes).any(|k| self.refused_copies.contains(&(k0.address, k)));
                    if planes <= 1 || refused || !matches!(body, Body::Stored(_)) {
                        adaptive::Held::Unresolvable
                    } else {
                        adaptive::Held::Waiting
                    }
                };
                let pass = live.pass(&cells, n, &held, &camera, &policy);
                remembered = !pass.remembered.is_empty();
                pass.tree
            };
            let ready: Vec<QuadAddress> = tree
                .nodes
                .iter()
                .map(|node| node.address)
                .filter(|a| {
                    planes > 1
                        && !self.resolves.quads.contains_key(a)
                        && (0..planes).all(|k| self.cache.contains(&key(*a, k)))
                })
                .collect();
            let mut grew = false;
            for address in ready {
                grew |= self.resolves.resolve(
                    &self.cache,
                    anchor,
                    address,
                    (n, planes),
                    &repeats,
                    (&source, landing),
                    &|k| self.cache.contains(k),
                );
            }
            // A merge remembered is made at the next pass: pass again now, not a frame later.
            if !grew && !remembered {
                self.live = live;
                return (tree, policy.deepest(&camera));
            }
        }
    }

    /// The most quads a refined level may cover: the samples the refinement is budgeted, the leaves whose tree the cache
    /// holds out of pressure and the canvas's `max_samples`.
    fn refine_cap(&self, n: usize) -> usize {
        let planes = self.planes();
        let samples = self.canvas.as_ref().map_or(usize::MAX, |c| c.max_samples()) / planes;
        (crate::real::quadtree::REFINE_SAMPLES / n.saturating_mul(n).max(1))
            .min(self.leaves_within(n))
            .min(samples / n.saturating_mul(n).max(1))
            .max(1)
    }

    /// `N`, the quad's texels across, as the side computes it: the tests'.
    #[cfg(test)]
    pub(crate) fn quad_resolution(&self) -> usize {
        self.quad_n()
    }

    /// `E`, as last told: the tests'.
    #[cfg(test)]
    pub(crate) fn copies(&self) -> u32 {
        self.settings.copies
    }

    /// The grid last drawn and the quads' texels across, where the quads were drawn.
    #[cfg(test)]
    pub(crate) fn drawn_grid(&self) -> Option<(Grid, usize)> {
        let d = self.drawn.as_ref()?;
        Some((d.grid, d.anchored.as_ref()?.1))
    }

    /// The planes each quad is: its centres and `E` copies, fewer where one quad's would pass what the device draws.
    fn planes(&self) -> usize {
        self.planes_within(self.quad_n(), self.quad_n())
    }

    /// The planes the picture of `grid` resolves: `E + 1`, fewer only where its layer of every copy's rows, or its
    /// records, would pass what the device draws; one with no canvas, which draws nothing.
    fn resolved_planes(&self, grid: &Grid, n: usize) -> u32 {
        let rows = grid.across[1] as usize * n;
        self.planes_within(rows, rows * grid.across[0] as usize * n) as u32
    }

    /// The copies past 0 the planner asks for beside each quad of `grid`: those the picture resolves.
    fn asked_copies(&self, grid: &Grid, n: usize) -> u32 {
        #[cfg(test)]
        if self.unclamped_copies {
            return self.settings.copies;
        }
        self.resolved_planes(grid, n) - 1
    }

    /// `E + 1`, at most the copies of a picture of `rows` rows and `samples` samples the canvas holds; at least one.
    fn planes_within(&self, rows: usize, samples: usize) -> usize {
        let Some(canvas) = &self.canvas else { return 1 };
        let caps = [
            canvas.max_rows() / rows.max(1),
            canvas.max_samples() / samples.max(1),
            #[cfg(test)]
            self.device_planes,
        ];
        capped_planes(self.settings.copies, &caps)
    }

    /// The anchors made so far: each a new march of the picture.
    #[cfg(test)]
    pub(crate) fn anchors(&self) -> u64 {
        self.anchors
    }

    /// The side asking for `E` copies as told, however many the picture resolves: a control's.
    #[cfg(test)]
    pub(crate) fn asking_unclamped_copies(mut self) -> Self {
        self.unclamped_copies = true;
        self
    }

    /// The side pinning the quads it draws and no others: a control's.
    #[cfg(test)]
    pub(crate) fn pinning_only_draws(mut self) -> Self {
        self.pins_only_draws = true;
        self
    }

    /// The quad cache.
    #[cfg(test)]
    pub(crate) fn cache_mut(&mut self) -> &mut QuadCache {
        &mut self.cache
    }

    /// The side with its live tree begun afresh at every landing: a control's.
    #[cfg(test)]
    pub(crate) fn resetting_live_per_landing(mut self) -> Self {
        self.live_per_landing = Some(None);
        self
    }

    /// The side whose source keeps only the marches each pass asks for: a control's.
    #[cfg(test)]
    pub(crate) fn keeping_the_asked_only(mut self) -> Self {
        self.keeps_the_asked_only = true;
        self
    }

    /// The sim keys of the quads whose marches the live tree has a use for, and the tree last drawn from: the tests'.
    #[cfg(test)]
    pub(crate) fn live_tree(&self) -> (Vec<SimConfig>, Option<adaptive::Tree>) {
        let Some((anchor, w)) = self.anchor.as_ref().zip(self.wanted.as_ref()) else {
            return (Vec::new(), None);
        };
        let sim = |address| Quad { address, n: w.n }.sim(anchor);
        let held = self.live.marches().into_iter().map(sim).collect();
        (held, Some(w.tree.clone()))
    }

    /// Every body the cache holds at `landing`, by address and copy: the tests'.
    #[cfg(test)]
    pub(crate) fn bodies_at(&self, landing: Option<u32>) -> Vec<(QuadKey, Body)> {
        self.cache
            .keys()
            .filter(|k| k.landing == landing)
            .filter_map(|k| Some((k.clone(), self.cache.peek(k)?.clone())))
            .collect()
    }

    /// The side whose frontier misses its `k`th update (counted from 1): a control's.
    #[cfg(test)]
    pub(crate) fn missing_frontier_update(mut self, k: u64) -> Self {
        self.frontier_skip = Some(k);
        self
    }

    /// The side whose frontier is kept as it is when its check disagrees: a control's.
    #[cfg(test)]
    pub(crate) fn keeping_a_stale_frontier(mut self) -> Self {
        self.frontier_kept_stale = true;
        self
    }

    /// Frames at rest whose queue was not the from-scratch rank's.
    #[cfg(test)]
    pub(crate) fn frontier_stale_frames(&self) -> u64 {
        self.frontier_stale_frames
    }

    /// Drops every quad the cache holds at `landing`: a control's, the per-landing snapshots not kept.
    #[cfg(test)]
    pub(crate) fn forget_landing(&mut self, landing: Option<u32>) {
        let gone: Vec<QuadKey> = self
            .cache
            .keys()
            .filter(|k| k.landing == landing)
            .cloned()
            .collect();
        for key in &gone {
            self.cache.remove(key);
        }
    }

    /// The side keyed on the sim key alone, drawing the horizon's quads wherever the playhead is: a control's.
    #[cfg(test)]
    pub(crate) fn ignoring_playhead(mut self) -> Self {
        self.ignores_playhead = true;
        self
    }

    /// The side with [`EngineSide::collect`] doing nothing: the quads are taken in when the figure is painted, after
    /// the panels have read the side.
    #[cfg(test)]
    pub(crate) fn uncollected(mut self) -> Self {
        self.uncollected = true;
        self
    }

    /// The side whose play waits `wait` for a landing to refine, not [`PLAY_WAIT`].
    #[cfg(test)]
    pub(crate) fn play_waiting(mut self, wait: Duration) -> Self {
        self.play_wait = wait;
        self
    }

    /// The side with a quad cache of `budget` bytes.
    #[cfg(test)]
    pub(crate) fn with_cache_of(mut self, budget: usize) -> Self {
        self.memory.hold_cache_at(budget);
        self.cache = QuadCache::with_budget(budget);
        self
    }

    /// The side on a device with `bytes` of memory for its quads and all else.
    #[cfg(test)]
    pub(crate) fn on_memory_of(mut self, bytes: u64) -> Self {
        self.memory.take_device_as(bytes);
        self
    }

    /// The side with its memory a browser page's that has taken `bytes`.
    #[cfg(test)]
    pub(crate) fn in_a_page_of(mut self, bytes: u64) -> Self {
        self.memory.take_page_as(bytes);
        self
    }

    /// The same side with the device's memory now `bytes`.
    #[cfg(test)]
    pub(crate) fn memory_moves_to(&mut self, bytes: u64) {
        self.memory.take_device_as(bytes);
    }

    /// The side with `fault` in its memory: a control's.
    #[cfg(test)]
    pub(crate) fn with_memory_fault(mut self, fault: memory::MemoryFault) -> Self {
        self.memory.fault = Some(fault);
        self
    }

    /// The side following gestures as `fault` has it.
    #[cfg(test)]
    pub(crate) fn mislaying_the_view(&mut self, fault: Option<NavigationFault>) {
        self.navigation_fault = fault;
    }

    /// The side that tells the playback clock wrong ([`ClockFault`]): a control's.
    #[cfg(test)]
    pub(crate) fn misleading_the_clock(mut self, fault: ClockFault) -> Self {
        self.clock_fault = Some(fault);
        self
    }

    /// The side on a device that holds at most `planes` planes of a picture.
    #[cfg(test)]
    pub(crate) fn on_device_of_planes(mut self, planes: usize) -> Self {
        self.device_planes = planes;
        self
    }

    /// The texels' size on screen in physical pixels at `level`.
    fn texel_px(&self, level: i32, n: usize) -> f64 {
        crate::real::quadtree::root_px(self.covered, self.figure_px)
            * engine::quadtree::pow2(-level)
            / n as f64
    }

    /// Where the refinement stands, `None` before the view has asked for any quad: what a capture waits on.
    pub fn refinement(&self) -> Option<Refinement> {
        let w = self.wanted.as_ref()?;
        let level = w.grid.level;
        Some(Refinement {
            level,
            screen_level: self.level.unwrap_or(level),
            texel_px: self.texel_px(level, w.n),
            quads: w.order.len(),
            held: w
                .order
                .iter()
                .filter(|a| self.cache.contains(&w.keys[a]))
                .count(),
            computing: self.flight.len(),
            can_refine: !w.tree.converged(),
            halted: self.halted || self.held,
            failed: self.failed.len(),
        })
    }

    /// The cells of the jobs the source holds.
    #[cfg(test)]
    pub(crate) fn jobs_in_flight(&self) -> Vec<QuadAddress> {
        self.flight.iter().map(|(_, key)| key.address).collect()
    }

    /// The quads the view needs, from `tree`: each leaf's quad, kept in the order nearest the view's centre first. A
    /// new anchor, `N`, source or picture grid starts afresh; a tree that grew only updates the quads.
    fn want(
        &mut self,
        anchor: &SimConfig,
        grid: Grid,
        n: usize,
        centre: [f64; 2],
        (tree, landing): (adaptive::Tree, Option<u32>),
        deepest: i32,
    ) {
        let same = |w: &Wanted| {
            w.anchor == self.anchors
                && w.n == n
                && w.source == self.settings.source
                && w.landing == landing
        };
        // A quad that has left forgets whether it was computed here; a new anchor, resolution or landing is other
        // quads.
        if self.wanted.as_ref().is_none_or(|w| !same(w)) {
            self.frontier = Frontier::new();
            self.frontier_readout.entries = 0;
            self.frontier_readout.margin = 0;
            self.failed.clear();
            self.refused_copies.clear();
            self.computed.clear();
            self.cancelled.clear();
            self.since = Some(Instant::now());
        }
        let moved = self
            .wanted
            .as_ref()
            .is_none_or(|w| !same(w) || w.grid != grid);
        if !moved && self.wanted.as_ref().is_some_and(|w| w.tree == tree) {
            if let Some(w) = &mut self.wanted {
                w.order = centre_first(w.keys.keys().copied().collect(), centre);
                w.deepest = deepest;
            }
            return;
        }
        let asked = asked(&tree, self.refine_cap(n));
        let keys: HashMap<QuadAddress, QuadKey> = asked
            .into_iter()
            .map(|address| {
                let quad = Quad { address, n };
                (
                    address,
                    QuadKey::from(anchor, &quad, self.settings.source.clone()).at_landing(landing),
                )
            })
            .collect();
        self.computed.retain(|a| keys.contains_key(a));
        if moved {
            self.halted = false;
            self.finishing = false;
        }
        self.dirty = true;
        let order = centre_first(keys.keys().copied().collect(), centre);
        let wanted = planner_wanted(&tree, &order);
        #[cfg(test)]
        let skip = {
            self.frontier_updates += 1;
            self.frontier_skip == Some(self.frontier_updates)
        };
        #[cfg(not(test))]
        let skip = false;
        if !skip {
            self.frontier.follow(&wanted);
        }
        self.frontier_due = true;
        self.wanted = Some(Wanted {
            anchor: self.anchors,
            grid,
            n,
            source: self.settings.source.clone(),
            landing,
            keys,
            order,
            tree,
            deepest,
        });
    }

    /// Recompute: the quads the view shows are dropped from the cache and the jobs in flight cancelled, so each quad
    /// is asked for again.
    fn recompute_quads(&mut self) {
        let planes = self.planes() as u32;
        if let (Some(w), Some(anchor)) = (&self.wanted, &self.anchor) {
            // Every quad of the tree, its copies with it: an interior quad kept would split the new tree from the old
            // pass's footprints.
            for node in &w.tree.nodes {
                let quad = Quad {
                    address: node.address,
                    n: w.n,
                };
                for copy in 0..planes {
                    self.cache
                        .remove(&w.key_at(anchor, quad.address, copy, w.landing));
                }
                self.computed.remove(&node.address);
            }
            for (address, key) in &w.keys {
                self.cache.remove(key);
                self.computed.remove(address);
            }
        }
        self.resolves = Resolves::default();
        self.live_under = None;
        self.failed.clear();
        self.refused_copies.clear();
        self.cancel_flight();
        self.halted = false;
        self.finishing = false;
        self.dirty = true;
    }

    /// Whether the cover cell `c` is worth asking for: not held, and not one whose every view cell below it is already
    /// drawn from a held quad (a zoom in on held quads asks for nothing coarser). A cell off the view, which the
    /// prefetch wants, has no view cell below it and is wanted.
    /// `whole`, the step's second half: a cover quad held checkered is still to ask.
    fn cover_needed(
        cache: &QuadCache,
        anchor: &SimConfig,
        w: &Wanted,
        c: QuadAddress,
        whole: bool,
    ) -> bool {
        let key_of = |address: QuadAddress| w.key_at(anchor, address, 0, w.landing);
        let held = if whole {
            cache.holds(&key_of(c))
        } else {
            cache.contains(&key_of(c))
        };
        if held {
            return false;
        }
        let below: Vec<QuadAddress> = w
            .grid
            .cells()
            .into_iter()
            .filter(|g| g.ancestor_at(c.level) == Some(c))
            .collect();
        if below.is_empty() {
            return true;
        }
        // In the whole half a cell drawn from a quad held checkered is still to do.
        let drawn: HashSet<QuadAddress> = draw::draw_list(&below, cache, &key_of)
            .iter()
            .filter(|d| !whole || cache.holds(&key_of(d.from)))
            .map(|d| d.cell)
            .collect();
        below.iter().any(|g| !drawn.contains(g))
    }

    /// Plans the quads to ask the source for (the planner's order over the cells the view wants, the pointer's point
    /// as the focus), cancels the jobs it says nothing wants and submits the rest; leaves the source idle where the
    /// view's quads are all held.
    fn schedule(&mut self, anchor: &SimConfig, rect: [f64; 4], pointer: Option<[f64; 2]>) {
        // A side that follows nothing keeps the picture it was opened on: nothing is queued.
        if self.quads().is_none() {
            self.queued = 0;
            return;
        }
        let Some(w) = &self.wanted else { return };
        let n = w.n;
        // Not checkering, a quad held checkered is still to do: its fill-in is to come. Every quad of the view counts,
        // asked or not: in a gesture the view's own wait, and a waiting export must not read the source idle.
        // Every copy the picture resolves, a refused one aside: in a gesture no copy past 0 is asked, and an export
        // waiting on a picture whose copies are still checkered must not read the source idle.
        #[cfg(test)]
        let todo_copies = if self.checker_controls.counts_copy_zero_only {
            0
        } else {
            self.asked_copies(&w.grid, n)
        };
        #[cfg(not(test))]
        let todo_copies = self.asked_copies(&w.grid, n);
        let todo = w
            .order
            .iter()
            .filter(|a| !self.failed.contains(a))
            .flat_map(|a| (0..=todo_copies).map(move |copy| (*a, copy)))
            .filter(|&(a, copy)| {
                if copy > 0 && self.refused_copies.contains(&(w.keys[&a].address, copy)) {
                    return false;
                }
                let key = w.key_at(anchor, a, copy, w.landing);
                let held = if self.checkering {
                    self.cache.contains(&key)
                } else {
                    self.cache.holds(&key)
                };
                !held
            })
            .count();
        #[cfg(test)]
        {
            let copies = self.asked_copies(&w.grid, n);
            self.copies_not_whole = w
                .order
                .iter()
                .filter(|a| !self.failed.contains(a))
                .flat_map(|a| (0..=copies).map(move |copy| (*a, copy)))
                .filter(|&(a, copy)| {
                    !self.refused_copies.contains(&(w.keys[&a].address, copy))
                        && !self.cache.holds(&w.key_at(anchor, a, copy, w.landing))
                })
                .count();
        }
        self.queued = if self.halted { 0 } else { todo };
        if self.halted {
            return;
        }
        // In a gesture: the cover, and the view's own quads already computing (they are not thrown away by a small
        // pan; one the view has left is no longer among the view's and is cancelled).
        // While stepping, the step's whole half asks a cover quad held checkered again: else the held half would go
        // on two landings at the next checkered half.
        #[cfg(test)]
        let whole_half = !self.checkering && !self.checker_controls.cover_any_flavour;
        #[cfg(not(test))]
        let whole_half = !self.checkering;
        let whole_half = whole_half && self.step.is_some();
        let asked: Vec<QuadAddress> = match &self.cover {
            None => w.order.clone(),
            Some(cover) => cover
                .iter()
                .copied()
                .filter(|c| Self::cover_needed(&self.cache, anchor, w, *c, whole_half))
                .chain(
                    w.order
                        .iter()
                        .copied()
                        .filter(|a| self.flight.iter().any(|(_, k)| k.same_entry(&w.keys[a]))),
                )
                .collect(),
        };
        // Every copy the picture resolves: a copy left behind would be marched two landings on the next half.
        let copies = self.asked_copies(&w.grid, w.n);
        let left = asked
            .iter()
            .filter(|a| !self.failed.contains(a))
            .flat_map(|a| (0..=copies).map(move |copy| (*a, copy)))
            .filter(|&(a, copy)| {
                let key = w.key_at(anchor, a, copy, w.landing);
                match self.checkering {
                    true => !self.cache.contains(&key),
                    false => !self.cache.holds(&key),
                }
            })
            .count();
        self.half = self.step.map(|(k, first)| (k, first, left == 0));
        let wanted = planner_wanted(&w.tree, &asked);
        // A quad whose job failed is not asked for again, any copy of it: every key of a plan shares the anchor and `N`.
        let failed: Vec<QuadAddress> = w
            .keys
            .iter()
            .filter(|(a, _)| self.failed.contains(a))
            .map(|(_, k)| k.address)
            .collect();
        let camera = planner::Camera {
            view: rect,
            pointer,
            rested: self.cover.is_none(),
        };
        // Only the copies the picture resolves are asked for: a copy never drawn would still be marched, and an `E` typed
        // in the millions would build millions of keys a frame.
        let settings = planner::Settings {
            copies: self.asked_copies(&w.grid, w.n),
            landing: w.landing,
            checkerboard: self.checkering,
            ..self.settings.clone()
        };
        // At rest the queue is the persistent frontier's, checked against the from-scratch rank after every update. Where
        // they disagree the frontier is rebuilt from the planner's inputs: don't only plan this frame from the rank, since
        // the frames after it read the frontier again and an unchanged tree brings no update to heal it.
        // The plan is unclear here; chose to rank a gesture's cover from scratch, since it is a new set every frame.
        let ranked = if self.cover.is_none() {
            let mut ranked = self.frontier.order(&camera, &settings);
            if std::mem::take(&mut self.frontier_due) {
                let truth = planner::rank(&camera, &settings, &wanted);
                let agrees = frontier::same_order(&ranked, &truth);
                let r = &mut self.frontier_readout;
                r.audits += 1;
                r.disagreements += u64::from(!agrees);
                r.last = Some(agrees);
                if !agrees {
                    #[cfg(test)]
                    let rebuild = !self.frontier_kept_stale;
                    #[cfg(not(test))]
                    let rebuild = true;
                    if rebuild {
                        self.frontier = Frontier::new();
                        self.frontier.follow(&wanted);
                    }
                    ranked = truth;
                }
            }
            #[cfg(test)]
            if !frontier::same_order(&ranked, &planner::rank(&camera, &settings, &wanted)) {
                self.frontier_stale_frames += 1;
            }
            ranked
        } else {
            planner::rank(&camera, &settings, &wanted)
        };
        if self.cover.is_none() {
            self.frontier_readout.entries = ranked.len();
            self.frontier_readout.margin = ranked
                .iter()
                .filter(|r| !sees(rect, r.wanted.address))
                .count();
        }
        let plan = planner::plan_ranked(
            &settings,
            anchor,
            w.n,
            &planner::Now {
                camera: &camera,
                wanted: &wanted,
                cache: &self.cache,
                in_flight: &self.flight,
                failed: &|key| {
                    failed.contains(&key.address)
                        || self.refused_copies.contains(&(key.address, key.copy))
                },
            },
            &ranked,
        );
        let cancelled: Vec<QuadAddress> = plan
            .cancel
            .iter()
            .filter_map(|job| self.flight.iter().find(|(j, _)| j == job))
            .map(|(_, key)| key.address)
            .collect();
        drop(failed);
        // While stepping in a gesture, every cover quad's march is kept, held or not: the next half continues it, so
        // a pan's landing is marched in halves rather than from zero each landing.
        #[cfg(test)]
        let keeps_cover = !self.checker_controls.drops_cover_marches;
        #[cfg(not(test))]
        let keeps_cover = true;
        let mut asked_keep = plan.keep.clone();
        if let (Some(cover), Some(_), true) = (&self.cover, self.step, keeps_cover) {
            let copies = settings.copies;
            for &c in cover {
                for copy in 0..=copies {
                    let key = w.key_at(anchor, c, copy, w.landing).at_landing(None);
                    if !asked_keep.contains(&key) {
                        asked_keep.push(key);
                    }
                }
            }
        }
        self.rank = plan.rank;
        if !cancelled.is_empty() {
            self.cancelled = cancelled;
        } else if todo == 0 {
            self.cancelled.clear();
        }
        let started = !plan.submit.is_empty();
        #[cfg(test)]
        {
            self.checkered_asks += plan.submit.iter().filter(|r| r.key.checkered).count() as u64;
            for r in &plan.submit {
                let half = (r.key.landing, r.key.checkered);
                if self.asked_flavours.last() != Some(&half) {
                    self.asked_flavours.push(half);
                }
            }
        }
        let mut jobs = Vec::new();
        if let Some(quads) = self.quads() {
            for job in &plan.cancel {
                quads.cancel(*job);
            }
            for request in &plan.submit {
                jobs.push((quads.submit(request), request.key.clone()));
            }
        }
        let tree = self.live.marches();
        #[cfg(test)]
        let tree = if self.keeps_the_asked_only {
            Vec::new()
        } else {
            tree
        };
        let keep = engine::quadtree::keep::order(&camera, &settings, anchor, n, &asked_keep, &tree);
        let keep = self.marches_within(&keep).to_vec();
        if let Some(quads) = self.quads() {
            quads.keep(&keep);
        }
        self.flight.retain(|(job, _)| !plan.cancel.contains(job));
        self.flight.extend(jobs);
        // A new job answers a new key: an older key's failure is not this one's, but a quad that failed stays marked.
        if started && self.failed.is_empty() {
            self.failure = None;
        }
    }

    /// The trace of the texel under the cursor as the worker last delivered it, for the tests.
    pub fn hover_trace(&self) -> Option<&engine::hover::Delivered> {
        self.hover.trace()
    }

    /// The pinned and kept orbits' runs and lines, for the tests.
    #[cfg(test)]
    pub fn orbits(&self) -> &crate::real::orbits::OrbitTraces {
        &self.orbits
    }

    /// The texel under the cursor, found in whichever quad of the drawn grid holds it: the quad's sim key, its size,
    /// the texel in it and the quad's field. None where the cursor is on no texel, or no quad that holds it is in
    /// the cache (a trace needs its field's outcome).
    fn hover_site(&self) -> Option<([usize; 2], HoverKey, &Field)> {
        self.hover_texel()
            .map(|(texel, key, field, _)| (texel, key, field))
    }

    /// [`Self::hover_site`], with the body of the quad drawn there, which holds the texel's stored record where the
    /// backend kept one; none for a side opened on a field.
    fn hover_texel(
        &self,
    ) -> Option<(
        [usize; 2],
        HoverKey,
        &Field,
        Option<&engine::field_service::Body>,
    )> {
        let at = self.store.render().hover.at?;
        let drawn = self.drawn.as_ref()?;
        let map = self.view_map(drawn)?;
        let plane = map.view_to_plane(at);
        let (sim, quad, texel, field, body) = if let Some(opened) = &drawn.opened {
            let quad = Quad::root(opened.field.size[0]);
            let texel = quad.texel_at(plane)?;
            (opened.sim.clone(), quad, texel, &opened.field, None)
        } else {
            let (anchor, n) = drawn.anchored.as_ref()?;
            let real = self.real_source();
            // The cells tile the plane, so a point is in one of them (on a shared edge, the first).
            let cell = drawn.grid.cells().into_iter().find(|address| {
                Quad {
                    address: *address,
                    n: *n,
                }
                .texel_at(plane)
                .is_some()
            })?;
            // A cell not held is drawn from its finest held ancestor ([`draw::draw_list`]), so the texel on screen is
            // that quad's: the trace is of the quad that is drawn, not of the one still to come.
            let (quad, texel, body) = std::iter::successors(Some(cell), QuadAddress::parent)
                .find_map(|address| {
                    let quad = Quad { address, n: *n };
                    let body = self.cache.peek(
                        &QuadKey::from(anchor, &quad, real.clone()).at_landing(drawn.landing),
                    )?;
                    Some((quad, quad.texel_at(plane)?, body))
                })?;
            (quad.sim(anchor), quad, texel, body.field(), Some(body))
        };
        let (gap, view) = self.smoothing(&map);
        let key = HoverKey {
            sim,
            size: quad.size(),
            texel,
            budget: None,
            gap,
            view,
            start: None,
        };
        Some((texel, key, field, body))
    }

    /// Where the hovered pixel's system is now on the legend's Chart position block: its stored record, the one the
    /// pixel is coloured from, through the source's CPU twin under the graph as drawn and the view's chart. None where
    /// no pixel is hovered.
    pub(crate) fn chart_mark(&self) -> Option<engine::contract::legend::ChartMark> {
        use engine::contract::legend::ChartMark;
        let (texel, _, _, body) = self.hover_texel()?;
        let Some(engine::field_service::Body::Stored(stored)) = body else {
            return Some(ChartMark::Unmarked(
                "no record of this pixel's system is held to mark it by".to_owned(),
            ));
        };
        let record = stored.record(texel[0], texel[1]);
        let state = record.read(&stored.read);
        let graph = self.compiler().drawn(&self.store.render().stain_graph);
        let (graph, _) = crate::real::chart_position_view(graph, self.store.sim());
        engine::contract::stain::chart_position::mark(
            &graph,
            self.store.sim(),
            &state,
            [record.ic.m0, record.ic.m1, record.ic.m2],
        )
    }

    /// The quad's texel under the cursor, as the key of its trace.
    pub(crate) fn hover_key(&self) -> Option<HoverKey> {
        self.hover_site().map(|(_, key, _)| key)
    }

    /// The delivered trace if it is of the texel `key` names: the same quad (its sim key and size) and texel, since a
    /// texel's index alone is the same in every quad of the grid.
    fn hover_trace_of(&self, key: &HoverKey) -> Option<&engine::hover::Trace> {
        let d = self.hover.trace()?;
        let t = d.result.as_ref().ok()?;
        (d.key.sim == key.sim && d.key.size == key.size && t.texel == key.texel).then_some(t)
    }

    /// How finely the line is drawn and where: [`SMOOTH_PX`] on the figure as the plane distance between two points,
    /// and the plane rectangle the figure shows, grown by a quarter. Both are held to powers of two, so a zoom or a pan
    /// asks for a new line only when it has changed the scale or the place by a factor, not at every frame.
    fn smoothing(&self, map: &ViewMap) -> (f64, [f64; 4]) {
        let [s0, t0, s1, t1] = self.span;
        let (a, b) = (map.view_to_plane([s0, t0]), map.view_to_plane([s1, t1]));
        let (u0, u1) = (a[0].min(b[0]), a[0].max(b[0]));
        let (v0, v1) = (a[1].min(b[1]), a[1].max(b[1]));
        let across = (u1 - u0).max(f64::MIN_POSITIVE);
        let gap = pow2_floor(SMOOTH_PX * across / self.figure_px[0].max(1.0));
        let step = pow2_floor(across / 4.0);
        let grow = across / 4.0;
        let snap = |x: f64, up: bool| {
            let k = x / step;
            (if up { k.ceil() } else { k.floor() }) * step
        };
        (
            gap.max(1e-9),
            [
                snap(u0 - grow, false),
                snap(v0 - grow, false),
                snap(u1 + grow, true),
                snap(v1 + grow, true),
            ],
        )
    }

    /// Hands the hover's tracer the texel under the cursor, and takes in what it has finished.
    fn follow_hover(&mut self) {
        self.hover.poll();
        let key = self.hover_key();
        self.hover.follow(key);
    }

    /// The landing this frame asks for, `playhead` the playhead's, and whether it asks it checkered (`checkering`).
    /// While stepping, a landing takes two frames' work at least: its first half asks the live set checkered at `k`
    /// (each quad's phase texels marched the one landing from `k − 1`), its second asks it whole at `k` (the other half
    /// marched the one landing), and the step goes on to `k + 1` only once every quad the second asked is held whole
    /// and the playhead is past `k`. So no texel of a quad drawn marches two landings on its turn. A quad refined away
    /// between the halves (a root its children replace) is not asked by the second, so its other half goes on two
    /// landings at its next march: its records are still the integration's own, it is not drawn while its children
    /// are, and asking it whole each landing costs a job a landing. Not stepping, or a playhead behind
    /// the step (a scrub back) or more than a landing ahead of it, the playhead's landing is asked whole: the fill-in
    /// or a catch-up. In a gesture a half asks the cover and the view's quads in flight.
    fn step_to(&mut self, playhead: Option<u32>) -> Option<u32> {
        // Cancelled on a picture a landing behind: its own landing is asked whole, wherever the playhead went.
        if self.finishing {
            if let Some(k) = self.presented.as_ref().and_then(|p| p.landing) {
                self.step = self.step.map(|_| (k, false));
                self.step_short = false;
                self.checkering = false;
                return Some(k);
            }
        }
        let Some(p) = playhead.filter(|_| self.stepping) else {
            self.step = None;
            self.step_short = false;
            self.checkering = false;
            return playhead;
        };
        // A step begins where the picture already stands whole, so the first landing played is a checkered half, not
        // a catch-up.
        let whole_at = self
            .presented
            .as_ref()
            .filter(|shown| shown.lag() == 0)
            .and_then(|shown| shown.landing)
            .filter(|&k| k <= p);
        // A playhead more than a landing ahead of the step (a scrub forward, or a source slower than the play) is caught
        // up whole: the step re-seats at it, and the landings between are never asked.
        #[cfg(test)]
        let reach = if self.checker_controls.no_catch_up {
            u32::MAX
        } else {
            1
        };
        #[cfg(not(test))]
        let reach = 1;
        let (k, first) = match self.step {
            Some((k, first)) if k <= p && p - k <= reach => (k, first),
            _ => (whole_at.filter(|&w| p - w <= reach).unwrap_or(p), false),
        };
        // A half is done when every quad it asked is held in its flavour: the view's at rest, in a gesture the cover's
        // and the view's in flight. Don't read the presented picture instead: in a gesture the view's own quads are
        // not asked, so a picture a landing behind would pin the step on its second half.
        let done = self.half == Some((k, first, true));
        #[cfg(test)]
        let skip_second = self.checker_controls.no_fill_in;
        #[cfg(not(test))]
        let skip_second = false;
        let (k, first) = match (done, first) {
            (false, _) => (k, first),
            (true, true) if skip_second => (k + u32::from(p > k), true),
            (true, true) => (k, false),
            (true, false) if p > k => (k + 1, true),
            (true, false) => (k, false),
        };
        self.step = Some((k, first));
        self.step_short = (first && !skip_second) || k < p;
        self.checkering = first;
        Some(k)
    }

    /// Halts a Cancel deferred for a fill-in once the picture is whole.
    fn finish_halt(&mut self) {
        // A quad failed: its fill-in will never come, so the halt does not wait on the lag.
        #[cfg(test)]
        let failed = !self.failed.is_empty() && !self.checker_controls.finishes_through_failure;
        #[cfg(not(test))]
        let failed = !self.failed.is_empty();
        if self.finishing && (failed || self.lag().is_none_or(|l| l == 0)) {
            self.finishing = false;
            self.halted = true;
            self.queued = 0;
            self.cancel_flight();
        }
    }

    /// Whether the canvas draws a computed field. It opens on a stand-in, a picture of no key: until a quad lands or a
    /// computed field is opened, there is nothing computed.
    fn drawn_computed(&self) -> bool {
        self.drawn
            .as_ref()
            .is_some_and(|d| d.anchored.is_some() || d.opened.is_some())
    }

    /// The playhead's landing on `anchor`'s grid: the landing the figure follows.
    fn playhead_landing(&self, anchor: &SimConfig) -> Option<u32> {
        let landing = engine::quadtree::playhead_landing(anchor, self.store.render().playhead.t);
        #[cfg(test)]
        let landing = landing.filter(|_| !self.ignores_playhead);
        landing
    }

    /// Draws the quads the cache holds as one picture where it changed, the held ones in the order that keeps the view's
    /// nearest quads last evicted.
    fn show_quads(&mut self, anchor: &SimConfig) {
        let (Some(w), Some(canvas)) = (&self.wanted, self.canvas.clone()) else {
            return;
        };
        // A new `tau` re-resolves the quads drawn, though no quad changed.
        let tau_moved = self
            .resolves
            .under
            .as_ref()
            .is_some_and(|(sim, ..)| sim.quality != anchor.quality);
        if !std::mem::take(&mut self.dirty) && !tau_moved {
            return;
        }
        for address in w.order.iter().rev() {
            self.cache.get(&w.keys[address]);
        }
        #[cfg(test)]
        let pins_view = !self.pins_only_draws;
        #[cfg(not(test))]
        let pins_view = true;
        // One picture is at one landing: the read side reads every record at one set of values, and a quad at another
        // landing would be left blank. So the playhead's landing is drawn once every cell has a quad there (its own or
        // an ancestor's); until then the picture stays at the landing it was drawn at, or moves to one a finished job
        // brings nearer the playhead. A new anchor has no picture to keep, so its quads are drawn as they arrive.
        // Playing, the next landing's picture is drawn once, as fine as it comes: don't draw it as its quads refine, or
        // every landing flickers from coarse to fine. A view that moved is drawn at once: the last picture does not
        // cover it.
        if self.playing
            && self.pictured == Some((self.anchors, self.covered))
            && self.drawn.as_ref().is_some_and(|d| d.landing != w.landing)
            && self.outstanding()
            && !(self.waited() && self.landed_share(anchor, w.landing) >= 1.0)
        {
            // The picture shown is on the canvas already: the leases go to the quads coming in. Don't leave them on the
            // old ones, or the cache holds two whole landings and passes its budget. Only the old one's baseline cover
            // stays, for a view moved meanwhile to be drawn from.
            let key = |address, copy| w.key_at(anchor, address, copy, w.landing);
            let draws = draw::draw_list(&w.grid.cells(), &self.cache, &|a| key(a, 0));
            let copies = self.resolved_planes(&w.grid, w.n);
            #[cfg(test)]
            let leased = self.clock_fault != Some(ClockFault::OldLeases);
            #[cfg(not(test))]
            let leased = true;
            if leased {
                lease(&mut self.cache, &draws, copies, &key);
                if pins_view {
                    let (cover, shown) = (self.cover.as_deref(), self.drawn.as_ref());
                    let shown = shown.map_or(w.landing, |d| d.landing);
                    pin_view(&mut self.cache, w, cover, anchor, shown, copies);
                    pin_coarsest(&mut self.cache, w, anchor, shown, copies);
                }
            }
            self.dirty = true;
            return;
        }
        let cells = w.grid.cells();
        let complete = |landing: Option<u32>| {
            let key_of = |address| w.key_at(anchor, address, 0, landing);
            draw::draw_list(&cells, &self.cache, &key_of).len() == cells.len()
        };
        let mine =
            |at: Option<(u64, Option<u32>)>| at.filter(|(a, _)| *a == self.anchors).map(|(_, l)| l);
        let order = |l: Option<u32>| l.map_or(u64::MAX, u64::from);
        let shown = mine(self.shown);
        let nearer = [mine(self.delivered), shown]
            .into_iter()
            .flatten()
            .filter(|l| order(*l) <= order(w.landing) && complete(*l))
            .max_by_key(|l| order(*l));
        let show = if complete(w.landing) {
            w.landing
        } else {
            nearer.or(shown).unwrap_or(w.landing)
        };
        // A cell not held is drawn from its finest held ancestor, so a zoom never shows a blank where a coarser quad
        // is held; the quads drawn are pinned until the next frame.
        let n = w.n;
        let key_of = |address: QuadAddress| w.key_at(anchor, address, 0, show);
        let draws = draw::draw_list(&cells, &self.cache, &key_of);
        let by_cell: HashMap<QuadAddress, &draw::Draw> =
            draws.iter().map(|d| (d.cell, d)).collect();
        let copies = self.resolved_planes(&w.grid, n);
        let copy_key = |address: QuadAddress, k: u32| w.key_at(anchor, address, k, show);
        lease(&mut self.cache, &draws, copies, &copy_key);
        if pins_view {
            let cover = self.cover.as_deref();
            pin_view(&mut self.cache, w, cover, anchor, show, copies);
            #[cfg(test)]
            let coarsest = !self.memory.forgets_the_coarsest();
            #[cfg(not(test))]
            let coarsest = true;
            if coarsest {
                pin_coarsest(&mut self.cache, w, anchor, show, copies);
            }
        }
        // A bundle part checkered and part whole is a fill-in under way: the picture shown stays until every copy is
        // whole. Don't draw it with copy 0 standing in for the others: its anti-aliasing would drop at every pause.
        // A copy the source refused is left out: its body held from before would pin the picture checkered, and it is
        // drawn as copy 0 ([`draw::copy_body`]).
        #[cfg(test)]
        let counts_refused = self.checker_controls.counts_refused_copies;
        #[cfg(not(test))]
        let counts_refused = false;
        let mixed = draws.iter().any(|d| {
            let zero = copy_key(d.from, 0);
            let flavours: Vec<bool> = (0..copies)
                .filter(|&k| {
                    k == 0 || counts_refused || !self.refused_copies.contains(&(zero.address, k))
                })
                .filter_map(|k| {
                    self.cache
                        .held_key(&copy_key(d.from, k))
                        .map(|h| h.checkered)
                })
                .collect();
            flavours.windows(2).any(|pair| pair[0] != pair[1])
        });
        if mixed && self.drawn.is_some() {
            self.dirty = true;
            return;
        }
        let repeats = engine::quadtree::repeat::Repeats::of_sim(anchor);
        let mut bodies = Vec::with_capacity(copies as usize);
        for k in 0..copies {
            let held: Vec<_> = cells
                .iter()
                .map(|a| {
                    let d = by_cell.get(a)?;
                    let key = |copy| copy_key(d.from, copy);
                    draw::copy_body(&self.cache, &repeats, d.from, n, &key, k).map(|b| (b, d.uv))
                })
                .collect();
            let parts: Vec<_> = held
                .iter()
                .map(|p| p.as_ref().map(|(b, uv)| (b.as_ref(), *uv)))
                .collect();
            let Some(body) = grid::assemble_from(&w.grid, n, &parts) else {
                return;
            };
            bodies.push(body);
        }
        let (grid_now, plane, n) = (w.grid, anchor.plane.clone(), w.n);
        // Each cell's checkerboard as drawn, where its copy 0 is held checkered: the texels it holds a landing behind.
        let parts: Vec<_> = cells
            .iter()
            .map(|a| {
                let d = by_cell.get(a)?;
                let k = show?;
                let held = self.cache.held_key(&key_of(d.from))?;
                held.checkered.then(|| {
                    let image = repeats.image(d.from);
                    (Checker::drawn(d.from, image, [n; 2], k), d.uv)
                })
            })
            .collect();
        let behind = grid::behind_from(&w.grid, n, &parts);
        let mut presented = crate::real::held::Presented {
            serial: self.serials + 1,
            anchors: self.anchors,
            grid: w.grid,
            n,
            planes: copies,
            landing: show,
            cells: cells
                .iter()
                .map(|a| by_cell.get(a).map(|d| (d.from, d.uv)))
                .collect(),
            shown: Vec::new(),
        };
        #[cfg(test)]
        let keep = !self.checker_controls.keeps_no_colour;
        #[cfg(not(test))]
        let keep = true;
        #[allow(unused_mut)]
        let (mut classes, shown) =
            crate::real::held::classes(self.presented.as_ref(), &presented, &behind, keep);
        #[cfg(test)]
        if self.checker_controls.keeps_every_colour {
            for c in classes.iter_mut() {
                *c = (*c).max(engine::render::pipeline_cache::HOLD_KEPT as u8);
            }
        }
        #[cfg(test)]
        {
            let kept = engine::render::pipeline_cache::HOLD_KEPT as u8;
            self.kept_texels += classes.iter().filter(|&&c| c == kept).count() as u64;
        }
        presented.shown = shown;
        match crate::real::Payload::of_bodies(bodies) {
            Ok(mut payload) => {
                payload.serial = presented.serial;
                let of = (presented.anchors, presented.grid, presented.n);
                if !behind.iter().any(|&b| b) {
                    self.whole_picture = Some((presented.serial, of));
                } else {
                    // The plan is unclear here; chose the picture's measured ranges (over its records, half a landing
                    // behind) for the behind texels too, because the landing before's own ranges are not held.
                    let read = payload.stored.as_ref().map(|s| s.read);
                    let behind_inputs = match (read, show) {
                        (Some(r), Some(k)) => engine::contract::stain::view::FrameInputs {
                            horizon_steps: engine::checkerboard::read_behind(r, k).horizon_steps,
                            ..payload.inputs
                        },
                        _ => payload.inputs,
                    };
                    payload.hold = Some(Arc::new(crate::real::held::PictureHold {
                        after: self.presented.as_ref().map_or(0, |p| p.serial),
                        classes,
                        behind: behind_inputs,
                        whole: self.whole_picture.filter(|w| w.1 == of).map(|w| w.0),
                    }));
                }
                self.serials = presented.serial;
                self.presented = Some(presented);
                canvas.set_payload(payload.marched(anchor));
                self.pictured = Some((self.anchors, self.covered));
                #[cfg(test)]
                {
                    self.drawn_from = draws.iter().map(|d| d.from).collect();
                }
                self.drawn = Some(Drawn {
                    plane,
                    grid: grid_now,
                    anchored: Some((anchor.clone(), n)),
                    landing: show,
                    opened: None,
                });
                self.shown = Some((self.anchors, show));
                // A failure stays while a quad of the view has failed; one of an older key goes with its picture.
                self.failure = self.failure.take().filter(|_| !self.failed.is_empty());
            }
            Err(why) => self.note(
                Severity::Error,
                Source::Integrator,
                format!("the field: {why}"),
            ),
        }
    }

    /// The share of the view's cells drawn at the playhead's landing, by their own quad or an ancestor's: the scrub's
    /// progress, landed quads over the view's quads. 1 where the view wants none.
    fn landed_share(&self, anchor: &SimConfig, landing: Option<u32>) -> f64 {
        let Some(w) = &self.wanted else { return 1.0 };
        let cells = w.grid.cells();
        if cells.is_empty() {
            return 1.0;
        }
        let key_of = |address| w.key_at(anchor, address, 0, landing);
        draw::draw_list(&cells, &self.cache, &key_of).len() as f64 / cells.len() as f64
    }

    /// Presents the picture shown again with no colour kept: every texel a landing behind shaded from its record under
    /// the landing before's inputs, the rest under the picture's. The same records drawn both ways: the kept-colour
    /// test's reference.
    #[cfg(test)]
    pub(crate) fn reshade_every_texel_behind(&self) {
        use engine::render::pipeline_cache::{HOLD_BEHIND, HOLD_FRESH};
        let (Some(canvas), Some(p)) = (&self.canvas, &self.presented) else {
            return;
        };
        let current = canvas.current().1;
        let Some(hold) = &current.hold else { return };
        let classes = p
            .shown
            .iter()
            .map(|&t| if t.is_some() && t != p.landing { HOLD_BEHIND } else { HOLD_FRESH } as u8)
            .collect();
        canvas.set_payload(crate::real::Payload {
            serial: current.serial | 1 << 62,
            hold: Some(Arc::new(crate::real::held::PictureHold {
                after: u64::MAX,
                classes,
                behind: hold.behind,
                whole: hold.whole,
            })),
            ..(*current).clone()
        });
    }

    /// How many landings the presented picture's stalest texel stands behind its landing; `None` before one is.
    pub fn lag(&self) -> Option<u32> {
        self.presented
            .as_ref()
            .map(crate::real::held::Presented::lag)
    }

    /// Whether the picture drawn is at the playhead's landing, all of the view's cells there: what the scrub's reading
    /// of 1 must coincide with.
    pub fn at_playhead(&self) -> bool {
        let (Some(w), Some(d)) = (&self.wanted, &self.drawn) else {
            return false;
        };
        let Some((anchor, _)) = &d.anchored else {
            return false;
        };
        // The playhead's landing, not the one asked: a step a half behind it is not at the playhead.
        d.landing == self.playhead_landing(anchor)
            && d.landing == w.landing
            && d.grid == w.grid
            && self.landed_share(anchor, w.landing) >= 1.0
    }

    /// Whether a quad of the view is still to come at the landing it is wanted at. A quad whose job failed is never asked
    /// for again: its pending leaf is not work to come.
    fn outstanding(&self) -> bool {
        let pending = self.wanted.as_ref().is_some_and(|w| {
            w.tree
                .pending()
                .iter()
                .any(|(a, _)| w.keys.contains_key(a) && !self.failed.contains(a))
        });
        self.quads_ref().is_some_and(QuadSource::busy)
            || ((pending || self.queued > 0)
                && self.quads_ref().is_some()
                && !self.halted
                && !self.held)
            || (self.memory.unsettled() && self.quads_ref().is_some() && !self.held)
    }

    /// Whether play has given the landing wanted its time to refine ([`PLAY_WAIT`]).
    fn waited(&self) -> bool {
        self.since.is_none_or(|t| t.elapsed() >= self.play_wait)
    }

    /// While play waits for the landing wanted, the quads pinned at the landing shown that are not its baseline cover or
    /// that cover's ancestors; `None` where the picture is at the landing wanted.
    #[cfg(test)]
    pub(crate) fn old_leases(&self) -> Option<usize> {
        let (w, anchor) = (self.wanted.as_ref()?, self.anchor.as_ref()?);
        let shown = self.drawn.as_ref()?.landing;
        if !self.playing || shown == w.landing {
            return None;
        }
        let copies = self.resolved_planes(&w.grid, w.n);
        let mut stay = Vec::new();
        for address in w.baseline() {
            stay.extend((0..copies).map(|k| w.key_at(anchor, address, k, shown)));
        }
        let pinned = self.cache.keys().filter(|k| self.cache.is_pinned(k));
        Some(
            pinned
                .filter(|k| k.landing == shown && !stay.iter().any(|s| s.same_entry(k)))
                .count(),
        )
    }

    /// The quads the picture was last drawn from, an ancestor's where the cell's own was not held.
    #[cfg(test)]
    pub(crate) fn drawn_from(&self) -> std::collections::BTreeSet<String> {
        self.drawn_from.iter().map(|a| a.to_string()).collect()
    }

    /// The quads of the view as the picture draws them, each its quad's sim key and its own body at the drawn landing;
    /// a cell drawn from an ancestor is left out.
    #[cfg(test)]
    pub(crate) fn drawn_bodies(&self) -> Vec<(SimConfig, engine::field_service::Body)> {
        let (Some(w), Some(d)) = (&self.wanted, &self.drawn) else {
            return Vec::new();
        };
        let Some((anchor, _)) = &d.anchored else {
            return Vec::new();
        };
        w.order
            .iter()
            .filter_map(|&address| {
                let body = self.cache.peek(&w.key_at(anchor, address, 0, d.landing))?;
                Some((Quad { address, n: w.n }.sim(anchor), body.clone()))
            })
            .collect()
    }

    /// How many schedule steps the side has asked: one each time the landing or flavour it asks changes, a half of a
    /// landing while checkering and a whole landing off.
    pub fn asks(&self) -> u64 {
        self.asks
    }

    /// The keys of the quads the picture's leaves are drawn from.
    #[cfg(test)]
    pub(crate) fn shown_keys(&self) -> Vec<QuadKey> {
        let Some(w) = &self.wanted else {
            return Vec::new();
        };
        let leaves: HashSet<QuadAddress> = w.tree.leaves.iter().map(|l| l.from).collect();
        leaves
            .iter()
            .filter_map(|a| w.keys.get(a).cloned())
            .collect()
    }

    /// The landing the picture drawn stands at, `None` the horizon's; none where no quad is drawn.
    pub fn drawn_landing(&self) -> Option<Option<u32>> {
        self.drawn
            .as_ref()
            .filter(|d| d.anchored.is_some())
            .map(|d| d.landing)
    }

    /// The view's map of the drawn picture's plane, `None` where the view is no pan and zoom of it: nothing is then read
    /// or drawn off the picture. A field opened ahead, of no anchor, is placed by its plane alone.
    fn view_map(&self, drawn: &Drawn) -> Option<ViewMap> {
        drawn.map(self.store.sim())
    }

    /// Takes the jobs the source has finished: a quad of the view is kept in the cache and the picture drawn again; a
    /// failure is logged and its quad marked.
    fn deliver(&mut self) {
        #[cfg(test)]
        self.unpin_before_storing();
        let budget = self.settings.in_flight.max(1);
        let Some((deliveries, marched)) = self.quads().map(|t| (t.poll(budget), t.marched()))
        else {
            return;
        };
        self.marched = marched;
        for delivery in deliveries {
            // A job cancelled after it finished is not in flight: its quad is not kept.
            let Some(at) = self.flight.iter().position(|(job, _)| *job == delivery.job) else {
                continue;
            };
            let (_, key) = self.flight.remove(at);
            // Copy 0's key names the cell; a copy past it is the same cell's. A job kept on the way to the playhead's
            // landing is the cell's at another landing: kept, and no failure or pass of the cell's at this one.
            let cell = self.wanted.as_ref().and_then(|w| {
                w.keys
                    .iter()
                    .find(|(_, k)| k.address == key.address && k.sim == key.sim)
                    .map(|(a, _)| (*a, w.landing == key.landing))
            });
            let address = cell.and_then(|(a, now)| now.then_some(a));
            if cell.is_some() && delivery.result.is_ok() {
                self.delivered = Some((self.anchors, key.landing));
            }
            match delivery.result {
                Err(why) if key.copy != 0 => {
                    if self.refused_copies.is_empty() {
                        self.note(
                            Severity::Warn,
                            Source::Integrator,
                            format!("supersampling copies: {why}; the picture shows the centres"),
                        );
                    }
                    self.refused_copies.insert((key.address, key.copy));
                }
                Err(why) => {
                    if let Some(address) = address {
                        self.failed.insert(address);
                    }
                    self.failure = Some(why.clone());
                    self.note(
                        Severity::Error,
                        Source::Integrator,
                        format!("the field: {why}"),
                    );
                }
                Ok(body) => {
                    // Only a finished pass reaches here, so what is kept is a whole quad. One of the view's is
                    // pinned at once, or the next delivery could evict it; `show_quads` takes the pins anew.
                    let of_view = (cell.is_some() && self.canvas.is_some()).then(|| key.clone());
                    #[cfg(test)]
                    let of_view = of_view.filter(|_| !self.pins_only_draws);
                    let now = self.wanted.as_ref().and_then(|w| w.keys.values().next());
                    let cost = planner::kept_cost(&key, now, delivery.cost);
                    if self.cache.insert_costed(key, body, cost) {
                        if let Some(key) = of_view {
                            self.cache.pin(&key);
                        }
                        if let Some(address) = address {
                            self.computed.insert(address);
                        }
                        self.dirty = true;
                    }
                }
            }
        }
    }

    /// How many times the stain has been assembled.
    pub fn assemblies(&self) -> u64 {
        self.compiler().assemblies()
    }

    /// The canvas, told the stain to draw first: the store's graph as last compiled.
    fn stained(&self) -> Option<Arc<crate::real::RealCanvas>> {
        let canvas = self.canvas.clone()?;
        let (graph, reads) = {
            let compiler = self.compiler();
            (
                compiler.drawn(&self.store.render().stain_graph),
                compiler.reads(),
            )
        };
        let (graph, projection) = crate::real::chart_position_view(graph, self.store.sim());
        canvas.set_projection(projection);
        canvas.set_stain(graph);
        canvas.set_reads(reads);
        Some(canvas)
    }

    fn compiler(&self) -> MutexGuard<'_, crate::real::stain::Compiler> {
        self.stain.lock().expect("the stain's lock")
    }

    /// Waits until the stain asked for is assembled: the tests'. A frame never waits.
    pub fn wait_for_stain(&self) {
        self.compiler().wait();
    }

    /// A side whose stain is compiled by `compiler`: the tests', whose assemblers are slow or held.
    #[cfg(test)]
    pub(crate) fn set_compiler(&mut self, compiler: crate::real::stain::Compiler) {
        self.stain = Mutex::new(compiler);
    }

    /// Logs what came of compiling the stain; nothing while it compiles, as its outcome is logged then.
    fn log_compiled(&mut self, outcome: crate::real::stain::Outcome) {
        use crate::real::stain::Outcome;
        let (severity, line) = match outcome {
            Outcome::Compiling => return,
            Outcome::Assembled(ms) => (Severity::Info, format!("stain recompiled · {ms:.1} ms")),
            Outcome::Cached => (
                Severity::Info,
                "stain recompiled · cached, its code unchanged".to_owned(),
            ),
            // A warning, not an error: an error opens the console over the editor, whose Problems pane has it already.
            Outcome::Failed(why) => (
                Severity::Warn,
                format!(
                    "stain does not compile: {}",
                    why.lines().next().unwrap_or_default()
                ),
            ),
        };
        self.note(severity, Source::Stain, line);
    }

    fn note(&mut self, severity: Severity, source: Source, line: String) {
        self.store.log(severity, source, line);
    }
}

impl RealSide {
    /// Which cells of the picture drawn are their own systems, not images of another quad: none to tell where the picture
    /// is no grid of quads.
    pub(crate) fn systems(&self) -> Option<crate::real::legend::Systems> {
        let d = self.drawn.as_ref()?;
        let (anchor, _) = d.anchored.as_ref()?;
        let repeats = engine::quadtree::repeat::Repeats::of_sim(anchor);
        Some(crate::real::legend::Systems {
            across: d.grid.across,
            own: d
                .grid
                .cells()
                .into_iter()
                .map(|a| repeats.image(a).canonical == a)
                .collect(),
        })
    }
}

impl EngineSide for RealSide {
    type Engine = StateStore;

    /// The store, what the stain's compiles have come to since logged first and the legend of what the figure draws,
    /// so the next snapshot read has them.
    fn engine(&mut self) -> &mut StateStore {
        let finished = self.compiler().finished();
        for outcome in finished {
            self.log_compiled(outcome);
        }
        let mut legend = match &self.canvas {
            Some(canvas) if self.drawn_computed() => canvas.legend(self.counted, self.systems()),
            _ => Default::default(),
        };
        // The mark follows the cursor, so it is set on the legend after the canvas's, whose classes it never touches.
        if legend.has_chart() {
            legend.mark_chart(self.chart_mark());
        }
        self.store.set_legend(legend);
        &mut self.store
    }

    fn is_mock(&self) -> bool {
        false
    }

    /// The canvas, the field over the whole viewport, when one is open, in the stain as last compiled.
    fn canvas(&self) -> Option<Arc<dyn Canvas>> {
        Some(self.stained()? as Arc<dyn Canvas>)
    }

    /// The canvas, told the placement first, so it draws the field into the shown figure's rect and the quads
    /// covering the figure's span around it ([`RealSide::follow`]); where no quad is drawn, the canvas background.
    fn figure(&self, placement: Placement) -> Option<Arc<dyn Canvas>> {
        let canvas = self.stained()?;
        // The quad drawn is placed in the figure by the view's map of its plane, a picture left where it last stood.
        let at = self
            .drawn
            .as_ref()
            .and_then(|drawn| Some((self.view_map(drawn)?, drawn.grid.rect())))
            .or_else(|| Some((ViewMap::identity(), self.stood.filter(|_| self.stale())?)))
            .map_or(placement, |(map, rect)| {
                crate::real::quadtree::rect_placement(placement, &map, rect)
            });
        canvas.set_placement(at);
        Some(Arc::new(crate::real::FigureCanvas(canvas)) as Arc<dyn Canvas>)
    }

    fn stale(&self) -> bool {
        self.canvas.as_ref().is_some_and(|c| c.stale())
    }

    /// The canvas told the background, the colour the window is cleared to. The figure's size in pixels is no part of
    /// the quad: a resize re-frames it and computes nothing.
    fn figure_view(&mut self, view: FigureView) {
        if let Some(canvas) = &self.canvas {
            canvas.set_background(view.background);
        }
        self.counted = Some(crate::real::legend::Counted {
            viewport: view.size,
            clip: view.clip,
        });
        let [x0, y0, x1, y1] = view.clip;
        self.figure_px = [
            f64::from(x1.saturating_sub(x0)),
            f64::from(y1.saturating_sub(y0)),
        ];
    }

    /// Plans the quads the span needs under the sim key as it stands and asks the source for those not held
    /// (`follow`): a key or resolution that changed makes other quads, a change of the span re-covers it.
    fn show_span(&mut self, span: [f64; 4]) {
        self.span = span;
        self.follow();
    }

    fn set_quad_resolution(&mut self, n: usize) {
        self.quad_n = n;
    }

    fn set_copies(&mut self, e: u32) {
        self.memory.ask(e);
        self.follow_budget(self.quad_n());
    }

    /// The leaves of the adaptive tree (the grid's cells where there is no tree), each where the view puts it on the
    /// figure, where its quad is in the cache and the queue, and why it stopped.
    fn quad_overlay(&self) -> Option<QuadOverlay> {
        let drawn = self.drawn.as_ref()?;
        let map = self.view_map(drawn)?;
        let w = self.wanted.as_ref().filter(|w| w.grid == drawn.grid);
        // Each region and the quad it shows: the tree's leaves, else the grid's cells each its own.
        let regions: Vec<(QuadAddress, QuadAddress, Option<adaptive::Decision>, i32)> = match w {
            Some(w) => {
                let roots = w
                    .tree
                    .nodes
                    .first()
                    .map_or(drawn.grid.level, |n| n.address.level);
                w.tree
                    .leaves
                    .iter()
                    .map(|l| (l.cell, l.from, Some(l.decision), l.from.level - roots))
                    .collect()
            }
            None => drawn
                .grid
                .cells()
                .into_iter()
                .map(|a| (a, a, None, 0))
                .collect(),
        };
        let in_hand: Vec<&QuadKey> = self.flight.iter().map(|(_, key)| key).collect();
        // A quad not held is drawn from its finest held ancestor: the draw list says which.
        let stale: HashMap<QuadAddress, QuadAddress> =
            w.zip(self.anchor.as_ref())
                .map_or_else(HashMap::new, |(w, anchor)| {
                    let key_of = |address| w.key_at(anchor, address, 0, w.landing);
                    let froms: Vec<QuadAddress> = regions.iter().map(|r| r.1).collect();
                    draw::draw_list(&froms, &self.cache, &key_of)
                        .into_iter()
                        .filter(|d| d.stale)
                        .map(|d| (d.cell, d.from))
                        .collect()
                });
        let quads = regions
            .into_iter()
            .map(|(cell, from, decision, depth)| {
                let key = w.and_then(|w| w.keys.get(&from));
                let state = match key {
                    Some(key) if in_hand.iter().any(|k| k.same_entry(key)) => QuadStatus::Computing,
                    Some(_) if self.failed.contains(&from) => QuadStatus::Failed,
                    Some(key) if self.cache.contains(key) && self.computed.contains(&from) => {
                        QuadStatus::Computed
                    }
                    Some(key) if self.cache.contains(key) => QuadStatus::FromCache,
                    Some(_) => QuadStatus::Queued,
                    None => QuadStatus::FromCache,
                };
                let facts = key.map_or(
                    Facts {
                        held: true,
                        ..Facts::default()
                    },
                    |key| Facts {
                        held: self.cache.contains(key),
                        in_flight: in_hand.iter().any(|k| k.same_entry(key)),
                        failed: self.failed.contains(&from),
                        ranked: true,
                        standing_in: false,
                    },
                );
                OverlayQuad {
                    rect: map.rect_in_view(cell.rect()),
                    address: cell,
                    state,
                    quad_state: QuadState::of(facts),
                    stale_from: stale.get(&from).copied(),
                    leaf: decision.map(|decision| LeafOf {
                        from,
                        depth,
                        decision,
                        merged: self.live.merged_back(cell),
                    }),
                }
            })
            .collect();
        Some(QuadOverlay {
            quads,
            level: drawn.grid.level,
            n: w.map_or(self.quad_n(), |w| w.n),
            cache: CacheUse {
                quads: self.cache.len(),
                bytes: self.cache.bytes(),
                budget: self.cache.budget(),
            },
            device: self.real_source_device(),
            stops: w.map_or_else(Vec::new, |w| w.tree.breakdown(w.deepest)),
            refused_by_trust: w.map_or(0, |w| w.tree.refused_by_trust.len()),
            balance_forced: w.map_or(0, |w| w.tree.balance_forced.len()),
            live: self.live.counts(),
            frontier: self.frontier_readout,
            resolves: self.resolves.quads.clone(),
            tau: self
                .resolves
                .under
                .as_ref()
                .map_or(self.store.sim().quality.tau, |(sim, ..)| sim.quality.tau),
        })
    }

    fn figure_ground(&self, background: [u8; 3]) -> Option<FigureGround> {
        let drawn = self.drawn.as_ref()?;
        let canvas = self.canvas.as_ref()?;
        let (size, rgba) = canvas.ground();
        Some(FigureGround {
            rect: self.view_map(drawn)?.rect_in_view(drawn.grid.rect()),
            size,
            rgba,
            background,
        })
    }

    fn figure_scalars(&self) -> Option<FigureScalars> {
        let drawn = self.drawn.as_ref()?;
        let canvas = self.canvas.as_ref()?;
        let mut scalars = canvas.scalars()?;
        scalars.rect = self.view_map(drawn)?.rect_in_view(drawn.grid.rect());
        Some(scalars)
    }

    fn figure_plane(&self) -> Option<FigurePlane> {
        let sim = self.store.sim();
        let on = |anchor: &SimConfig| {
            Some(FigurePlane {
                map: placed(anchor, sim)?,
                anchor: anchor.keyed(),
            })
        };
        // A side that computes no quads has no anchor: the view is then its own.
        self.anchor.as_ref().and_then(on).or_else(|| {
            Some(FigurePlane {
                anchor: sim.keyed(),
                map: ViewMap::identity(),
            })
        })
    }

    fn recompute(&mut self) {
        self.restart = true;
    }

    fn set_planner(&mut self, controls: PlannerControls) {
        self.settings.foveation = planner::Foveation {
            on: controls.foveation,
            weight: controls.focus_weight,
        };
        self.set_stand_in(controls.stand_in);
        self.set_gpu(controls.gpu);
        self.time = Some(controls.time);
        self.gestures = controls.motion;
        self.refining = controls.refine;
        if self.max_rel_depth != controls.max_rel_depth {
            self.max_rel_depth = controls.max_rel_depth;
            self.dirty = true;
        }
        let budget = crate::real::paced::frame_budget_of_ms(controls.frame_budget_ms);
        for source in [self.source.as_deref_mut(), self.gpu.as_deref_mut().ok()]
            .into_iter()
            .flatten()
        {
            source.set_frame_budget(budget);
        }
    }

    fn stand_in(&self) -> bool {
        self.use_stand_in
    }

    fn on_gpu(&self) -> bool {
        self.use_gpu
    }

    fn refining(&self) -> Option<f64> {
        self.scrub.reading
    }

    fn collect(&mut self) {
        #[cfg(test)]
        if self.uncollected {
            return;
        }
        if self.held || self.quads_ref().is_none() {
            return;
        }
        let Some(anchor) = self.anchor.clone().filter(|_| self.wanted.is_some()) else {
            return;
        };
        self.deliver();
        self.collected = true;
        // The playhead's landing now, not the one the quads were last asked for: on the frame a scrub lands the panel
        // already reads its start.
        let landing = self.playhead_landing(&anchor);
        let share = self.landed_share(&anchor, landing);
        self.scrub.frame(self.anchors, landing, share);
    }

    fn gpu_refused(&self) -> Option<String> {
        self.gpu.as_ref().err().cloned()
    }

    fn chart_square(&self) -> Option<[f64; 4]> {
        let drawn = self.drawn.as_ref()?;
        Some(self.view_map(drawn)?.rect_in_view([0.0, 0.0, 1.0, 1.0]))
    }

    fn quad_queue(&self) -> Option<QuadQueue> {
        let drawn = self.drawn.as_ref()?;
        let w = self.wanted.as_ref()?;
        let map = self.view_map(drawn)?;
        let rect = |a: QuadAddress| (a, map.rect_in_view(a.rect()));
        let ranked = self
            .rank
            .iter()
            .filter(|a| {
                w.keys.get(a).is_some_and(|k| !self.cache.contains(k)) && !self.failed.contains(a)
            })
            .map(|&a| rect(a))
            .collect();
        Some(QuadQueue {
            ranked,
            cancelled: self.cancelled.iter().map(|&a| rect(a)).collect(),
            in_flight: self.flight.len(),
        })
    }

    fn hold_compute(&mut self, held: bool) {
        self.held = held;
    }

    fn layer_shown(&mut self, shown: bool) {
        self.layer_shown = shown;
    }

    fn cancel_compute(&mut self) {
        // A picture a landing behind half its texels is not one to stop at: its fill-in, one landing, is finished first
        // and the side halts then ([`RealSide::finish_halt`]).
        #[cfg(test)]
        let finish = !self.checker_controls.halts_checkered;
        #[cfg(not(test))]
        let finish = true;
        if finish && self.lag().is_some_and(|l| l > 0) {
            self.finishing = true;
            return;
        }
        self.halted = true;
        self.queued = 0;
        self.cancel_flight();
        // Blurred means loading, and nothing is: don't leave the picture up, or an export waits for quads that never
        // come.
        #[cfg(test)]
        if self.navigation_fault == Some(NavigationFault::CancelKeepsThePicture) {
            return;
        }
        if self.stale() {
            self.take_down();
        }
    }

    fn failure(&self) -> Option<String> {
        self.failure.clone()
    }

    fn exporting(&mut self, waiting: bool) {
        self.exporting = waiting;
        #[cfg(test)]
        if self.checker_controls.ignores_export {
            self.exporting = false;
        }
    }

    fn whole(&self) -> bool {
        #[cfg(test)]
        if self.checker_controls.ignores_export {
            return true;
        }
        // Once a frame has been followed under the export, a texel a landing behind is work still to come (its
        // fill-in), so nothing to come is the whole picture, or all of it that halted, held or failed quads let be.
        // Don't release on `computing` alone before that frame: a checkered picture in play has nothing in flight.
        // In a gesture the view's own quads are not asked, but `queued` still counts them, so the source never idles
        // on the cover with a texel behind.
        self.export_followed && !self.computing() && self.lag().is_none_or(|l| l == 0)
    }

    /// Whether the source has jobs still to come, so the app draws on until they are in.
    fn computing(&self) -> bool {
        // An orbit's run or line to come keeps the app drawing; it is no part of the field the playback clock waits for.
        self.outstanding()
            || self.hover.pending()
            || self.orbits.pending()
            // A step short of the playhead, or at its first half, has halves to come.
            || (self.step_short && !self.halted && !self.held)
            || self.finishing
    }

    fn progress(&self) -> Option<(u64, u64)> {
        self.quads_ref().and_then(QuadSource::progress)
    }

    fn marched(&self) -> Option<MarchCount> {
        self.quads_ref().map(|_| self.marched)
    }

    fn memory(&self) -> Option<MemoryReading> {
        self.quads_ref().map(|_| self.reading())
    }

    fn measure_region(&self, view: [f64; 4]) -> Option<RegionKey> {
        // The region is clipped to the drawn grid; with no canvas yet the figure is the key's own plane, unmoved: the root quad.
        let (map, quad) = match &self.drawn {
            Some(drawn) => (self.view_map(drawn)?, drawn.grid.rect()),
            None => (ViewMap::identity(), Quad::root(1).rect()),
        };
        let a = map.view_to_plane([view[0], view[1]]);
        let b = map.view_to_plane([view[2], view[3]]);
        let plane = [
            a[0].min(b[0]).max(quad[0]),
            a[1].min(b[1]).max(quad[1]),
            a[0].max(b[0]).min(quad[2]),
            a[1].max(b[1]).min(quad[3]),
        ];
        if plane[2] <= plane[0] || plane[3] <= plane[1] {
            return None;
        }
        Some(RegionKey {
            sim: self
                .anchor
                .clone()
                .unwrap_or_else(|| self.store.sim().clone()),
            plane,
            view: map.rect_in_view(plane),
            parallel: cfg!(not(target_arch = "wasm32")),
        })
    }

    fn measure_backend(&self) -> Option<crate::dimension::Backend> {
        let source = self.real_quads_ref()?;
        Some((source.backend()?, source.device()))
    }

    fn time_source(&mut self) -> Option<&mut dyn TimeSource> {
        Some(&mut self.clock)
    }

    /// Whether playback may leave the playhead's landing: the figure is drawn there, refined as at rest or as far as it
    /// came within [`PLAY_WAIT`], or nothing more will come of waiting (no quads are followed, Cancel stopped them, or
    /// the ones missing failed).
    ///
    /// Don't pass it at the first complete cover: the playhead would leave before any quad is refined, and play would
    /// draw the coarsest quads alone however fast the machine.
    ///
    /// Nor at the checkered half, though every quad of it is held and the picture stands at the playhead: the half waiting
    /// would then stand two landings behind it.
    ///
    /// The plan is unclear here; chose to hold the playhead while the Stain page hides the figure, because no quad is
    /// asked for there.
    fn landing_whole(&self) -> bool {
        #[cfg(test)]
        if self.clock_fault == Some(ClockFault::Unwaited) {
            return true;
        }
        if self.canvas.is_none() || self.quads_ref().is_none() {
            return true;
        }
        let (Some(w), Some(anchor)) = (&self.wanted, &self.anchor) else {
            return false;
        };
        if self.held || w.landing != self.playhead_landing(anchor) {
            return false;
        }
        let done = !self.outstanding();
        let whole = self.lag().is_none_or(|landings| landings == 0);
        #[cfg(test)]
        let whole = whole || self.clock_fault == Some(ClockFault::HalfUnread);
        self.halted
            || (self.at_playhead() && whole && (done || self.waited()))
            || (done && !self.failed.is_empty())
    }

    fn standing(&mut self, transport: Transport) -> Figure {
        self.playing = transport.playing;
        self.playing_forward = transport.playing && transport.speed > 0.0;
        let looping = transport.playing && transport.looping;
        let at_playhead = self.landing_whole();
        let stop = self.store.sim().escape.stop_on_escape;
        let latched = looping
            && at_playhead
            && self.at_playhead()
            && self
                .canvas
                .as_ref()
                .is_some_and(|c| c.latched(self.counted, stop));
        #[cfg(test)]
        let latched = latched && self.clock_fault != Some(ClockFault::LatchUnread);
        Figure {
            at_playhead,
            latched,
        }
    }

    fn trace(&self) -> Option<&Trace> {
        None
    }

    fn stain_content(&self) -> Option<crate::stain::Content> {
        let mut drawn = self
            .canvas
            .as_ref()
            .map(|c| c.reported())
            .unwrap_or_default();
        let stale = self.stale();
        #[cfg(test)]
        let stale =
            stale && self.navigation_fault != Some(NavigationFault::StainReadsThePictureLeft);
        // The ranges measured and the note are of the records drawn, a picture the view has left.
        if stale {
            drawn.ranges.clear();
            drawn.notes.clear();
        }
        let graph = &self.store.render().stain_graph;
        let mut content = self.compiler().content(graph, &drawn);
        content.run = self.canvas.as_ref().map(|c| c.run());
        Some(content)
    }

    /// The figure's own picture, the span shown over the preview's whole rect, in the stain as last compiled; none while
    /// the canvas holds only the stand-in it opened on. A picture the view has left is taken down: a stain is not to be
    /// judged on it. Don't return `None` in its place, though no quad is held: the page's preview is the only draw
    /// there, and a stain compiles as it is drawn.
    fn preview(&self) -> Option<Arc<dyn Canvas>> {
        #[cfg(test)]
        if self.navigation_fault == Some(NavigationFault::NoPreviewOfThePictureLeft) && self.stale()
        {
            return None;
        }
        if self.stale() {
            self.take_down();
        }
        // No picture is drawn once one is left, so a picture that is not computed is the stand-in.
        if self.source.is_some() && self.drawn.is_some() && !self.drawn_computed() {
            return None;
        }
        self.figure(Placement::of_span(self.span))
    }

    /// Compiles the store's graph, off this thread; what comes of it is logged from the stain, now or when it is done.
    fn recompile(&mut self) {
        let outcome = self.compiler().compile(&self.store.render().stain_graph);
        self.log_compiled(outcome);
    }

    fn compiling(&self) -> bool {
        let drawn = self.canvas.as_ref().is_some_and(|c| c.drew_compiling());
        self.compiler().compiling() || drawn
    }

    /// The trace of the texel under the cursor, on the figure at the view's map of the drawn plane, so a pan or a zoom
    /// moves it and recomputes nothing; the label is the field's outcome for that texel.
    fn hover_path(&self) -> Option<HoverPath> {
        let (texel, key, field) = self.hover_site()?;
        let map = self.view_map(self.drawn.as_ref()?)?;
        let o = field.at(texel[0], texel[1]);
        let label = engine::contract::display::name_of(o.state, o.detail).map(str::to_owned);
        let trace = self.hover_trace_of(&key);
        Some(HoverPath {
            label,
            ..trace.map_or_else(HoverPath::default, |t| {
                let points = t.points.iter().copied();
                HoverPath::of(t, (points, t.ink.clone(), &t.marks), &map)
            })
        })
    }

    fn orbit_paths(&mut self, orbits: &[Start]) -> Vec<Option<HoverPath>> {
        let sim = self.store.sim().clone();
        self.orbits.follow(orbits, &sim);
        // On the drawn plane, as the hover's line is, so a pan or a zoom places nothing again; on the view's own where no
        // picture of it is drawn (a tilt in hand).
        let drawn = self
            .drawn
            .as_ref()
            .and_then(|d| Some((&d.plane, self.view_map(d)?)));
        let (plane, map) = drawn.unwrap_or((&sim.plane, ViewMap::identity()));
        let (gap, view) = self.smoothing(&map);
        let on = SimConfig {
            plane: plane.clone(),
            ..sim.keyed()
        };
        self.orbits.place(&(on, gap, view));
        orbits
            .iter()
            .map(|z| {
                let (trace, (on, ..), line) = self.orbits.line(z, &sim)?;
                let map = ViewMap::between(&on.plane, &sim.plane).unwrap_or(ViewMap::identity());
                let points = line.points.iter().map(|p| p.at);
                let ink = line.points.iter().map(|p| p.ink).collect();
                Some(HoverPath::of(trace, (points, ink, &line.marks), &map))
            })
            .collect()
    }

    /// The sample of the trace under the cursor, once the march is in.
    fn hover_sample(&self, snapshot: &Snapshot) -> Option<Sample> {
        let at = snapshot.render.hover.at?;
        let key = self.hover_key()?;
        let trace = self.hover_trace_of(&key)?;
        Some(engine::hover::sample::of(
            trace,
            at,
            snapshot.render.playhead.t,
            snapshot.sim.horizon.t,
        ))
    }

    fn compare(&mut self, key: TraceKey) -> bool {
        if !self.compares {
            return false;
        }
        let rounds = self.rounds.clone();
        self.tracer
            .get_or_insert_with(|| engine::inspector::gpu_trace::TraceService::spawn(rounds))
            .request(key);
        true
    }

    fn compared(&mut self) -> Option<engine::inspector::gpu_trace::Delivered> {
        self.tracer.as_ref()?.take()
    }

    /// The pinned IC marched as a one-texel field under the sim key as it stands and read at the playhead, as the hover's
    /// sample is. None where the key or the decode is refused.
    fn compute_ic(&mut self, ic: &Latent, at: [f64; 2]) -> Option<Sample> {
        let key = engine::hover::ic_key(self.store.sim(), *ic).ok()?;
        self.pinned_sample(key, at)
    }

    fn reintegrate(&mut self, sample: &Sample) -> Option<Sample> {
        let key = engine::hover::orbit_key(self.store.sim(), &sample.start).ok()?;
        self.pinned_sample(key, sample.at)
    }
}

/// The mock engine, with its canvas when one is open, and its canned profiler trace (R-390).
pub struct MockSide {
    engine: crate::mock::MockEngine,
    canvas: Option<Arc<crate::mock::canvas::MockCanvas>>,
    trace: Trace,
}

impl MockSide {
    /// The mock engine `engine`, drawing through `canvas` if given.
    pub fn new(
        engine: crate::mock::MockEngine,
        canvas: Option<Arc<crate::mock::canvas::MockCanvas>>,
    ) -> Self {
        Self {
            engine,
            canvas,
            trace: crate::mock::profile::trace(),
        }
    }
}

impl EngineSide for MockSide {
    type Engine = crate::mock::MockEngine;

    fn engine(&mut self) -> &mut crate::mock::MockEngine {
        &mut self.engine
    }

    fn is_mock(&self) -> bool {
        true
    }

    /// The canvas, told the mock's chart and marks first, so it draws the stand-in for the chart as it stands,
    /// with the hover path and the quad lines the mock draws into it.
    fn canvas(&self) -> Option<Arc<dyn Canvas>> {
        let canvas = self.canvas.clone()?;
        canvas.set_chart(self.engine.plane());
        canvas.set_marks(self.engine.marks());
        Some(canvas as Arc<dyn Canvas>)
    }

    /// The canvas, told the mock's chart, the placement and the marks over the viewport's span of the field first, so
    /// it draws the stand-in at the shown layout's scale over the whole viewport, the fake quads' bounds over it too.
    fn figure(&self, placement: Placement) -> Option<Arc<dyn Canvas>> {
        let canvas = self.canvas.clone()?;
        canvas.set_chart(self.engine.plane());
        canvas.set_debug_view(self.engine.debug_view());
        let span = self.engine.figure_span(placement);
        canvas.set_placement(placement, self.engine.marks_over(span));
        Some(Arc::new(crate::mock::canvas::FigureCanvas(canvas)) as Arc<dyn Canvas>)
    }

    /// The mock told Fit's scale, at which its fake quads split (R-468 E3).
    fn fit(&mut self, k: Option<f64>) {
        self.engine.set_fit(k);
    }

    /// The canvas told the background and the debug view, and the mock told the figure's pixels and the region its
    /// test hook flags, which it counts for the legend's "Debug" key and warns of inside `[0,1]²` (R-467 D5, D7, D8).
    fn figure_view(&mut self, view: FigureView) {
        let invalid = self
            .canvas
            .as_ref()
            .map_or(crate::mock::canvas::NO_INVALID, |c| {
                c.set_background(view.background);
                c.invalid()
            });
        self.engine.observe(&view, invalid);
    }

    /// The mock integrates the fake quads over `span` it does not hold yet ([`crate::mock::MockEngine::show_span`]).
    fn show_span(&mut self, span: [f64; 4]) {
        self.engine.show_span(span);
    }

    fn time_source(&mut self) -> Option<&mut dyn TimeSource> {
        Some(self.engine.clock())
    }

    fn trace(&self) -> Option<&Trace> {
        Some(&self.trace)
    }

    fn stain_content(&self) -> Option<crate::stain::Content> {
        Some(crate::mock::stain::content(self.engine.graph()))
    }

    /// The preview through the canvas, told the chart and the look of the mock's graph first.
    fn preview(&self) -> Option<Arc<dyn Canvas>> {
        let canvas = self.canvas.clone()?;
        canvas.set_chart(self.engine.plane());
        canvas.set_look(crate::mock::stain::look(self.engine.graph()));
        Some(Arc::new(crate::mock::canvas::PreviewCanvas(canvas)) as Arc<dyn Canvas>)
    }

    fn recompile(&mut self) {
        self.engine.recompile();
    }

    fn compute_ic(&mut self, ic: &Latent, at: [f64; 2]) -> Option<Sample> {
        Some(self.engine.compute_ic(ic, at))
    }
}
