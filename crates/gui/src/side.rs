//! The engine-side adapter (RQ-247): it constructs the engine the app runs on and says whether it is the mock, which
//! the footer's "mock engine" tag and the window title read (REQ-GUI-167; RQ-248). It hands the app the canvas, §1's
//! sanctioned exception, when the engine side has one, the time source the app's clock reads (RQ-246), the profiler
//! trace the Profiler window reads, in profiler schema v1's shape (R-56; render_gui_spec §G5), and the Stain editor's
//! content and preview (render_gui_spec Part II §1; R-390), drawn through the canvas as the figure is. The figure is
//! drawn at the placement the app gives, the shown figure's rect in the viewport, so with the egui layer hidden it fills
//! the window (R-406); the Chart builder's quick render and the preview never take that placement.

use std::sync::{Arc, Mutex, MutexGuard};

use engine::contract::canvas::Canvas;
use engine::contract::interface::EngineInterface;
use engine::contract::log::{Severity, Source};
use engine::contract::profile::Trace;
use engine::contract::quality::DeviceTier;
use engine::contract::render_state::RenderState;
use engine::contract::sample::Sample;
use engine::contract::sim_config::{Latent, Plane, SimConfig};
use engine::contract::store::StateStore;
use engine::field_service::{FieldKey, FieldService, Frame};
use engine::tile::cache::{TileCache, TileKey};
use engine::tile::{Tile, ViewMap};

use crate::clock::TimeSource;
use crate::layout::{Layout, Placement};

/// What the app needs from the engine side.
pub trait EngineSide {
    /// The engine, through its GUI-facing interface only.
    type Engine: EngineInterface;

    /// The engine.
    fn engine(&mut self) -> &mut Self::Engine;

    /// Whether the engine is the mock.
    fn is_mock(&self) -> bool;

    /// The canvas the field is drawn through over its whole viewport, as the Chart builder's quick render draws it;
    /// `None` draws none.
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

    /// The span of the field the figure shows this frame, `[s₀, t₀, s₁, t₁]` of the field's `[0, 1]²`, `t` Y-up: the
    /// engine side computes only what of it it does not already hold, keeping what it has, so a canvas resized by a
    /// splitter or by F3 is re-framed, never re-integrated (R-406; R-462 J4). It is no `SetField`: the contract has no
    /// viewport field.
    fn show_span(&mut self, span: [f64; 4]);

    /// The tile's texel resolution `N`, told each frame before [`EngineSide::show_span`]. Nothing by default: the mock
    /// has no tile.
    fn set_tile_resolution(&mut self, _n: usize) {}

    /// Whether a GPU backend can be switched to. None by default: the mock has no backend.
    fn has_gpu(&self) -> bool {
        false
    }

    /// Where the field is computed now.
    fn backend(&self) -> DeviceTier {
        DeviceTier::Cpu
    }

    /// Switches the field to `tier`, recomputing it from `t = 0` where that is a change; the GPU's is refused where
    /// there is none. Nothing by default.
    fn set_backend(&mut self, _tier: DeviceTier) {}

    /// Where the tile drawn is on the figure and what it is, for the debug overlay; `None` where there is none.
    fn tile_overlay(&self) -> Option<TileOverlay> {
        None
    }

    /// The time source the app's clock reads; `None` holds the clock.
    fn time_source(&mut self) -> Option<&mut dyn TimeSource>;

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

    /// The Run window's Recompute: the field again for the sim key as it stands, though it is the one drawn. Nothing
    /// by default: the mock integrates nothing.
    fn recompute(&mut self) {}

    /// The Run window's Cancel: stops the field being computed, keeping the picture drawn. Nothing by default.
    fn cancel_compute(&mut self) {}

    /// Whether the field is being computed in the background, so the app draws on until its frames are in.
    fn computing(&self) -> bool {
        false
    }

    /// The samples of the field's job done and the samples it marches, `(done, total)`; none where there is no job or
    /// the engine side cannot say how far it is (the indicator then shows no bar).
    fn progress(&self) -> Option<(u64, u64)> {
        None
    }

    /// The engine side's own work for this frame, before the frame draws: a field computed a little at a time takes
    /// its next share here. Nothing by default.
    fn work(&mut self) {}

    /// Holds (`true`) or releases (`false`) the field's computing: while held nothing is started or stepped, and a
    /// Recompute asked for meanwhile runs on release. The device prompt holds it until its OK. Nothing by default: the
    /// mock integrates nothing.
    fn hold_compute(&mut self, _held: bool) {}

    /// `computeIC` (trajectory_viewing §1, §6): the sample of the IC `ic`, given at the figure point `at`, integrated
    /// under the sim key as it stands and read at the playhead, as the hover's sample is: what the Trajectory panel's
    /// pin re-integrates (R-453 D1, D5). `None` when the engine side has none.
    fn compute_ic(&mut self, ic: &Latent, at: [f64; 2]) -> Option<Sample>;
}

/// What the tile debug overlay draws: the tile's rectangle on the figure, in the figure's own `(s, t)` coordinates, and
/// what the tile is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TileOverlay {
    /// The tile's rectangle, `[s₀, t₀, s₁, t₁]`.
    pub rect: [f64; 4],
    /// The tile's address and texel resolution.
    pub tile: Tile,
    /// Whether the tile drawn came from the cache, not a pass.
    pub from_cache: bool,
    /// The tiles the cache holds and their bytes.
    pub cache: CacheUse,
}

/// How full the tile cache is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CacheUse {
    /// The tiles held.
    pub tiles: usize,
    /// Their bytes.
    pub bytes: usize,
    /// The budget in bytes.
    pub budget: usize,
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

/// The tile on the canvas: its address and resolution, and the plane of the key it was computed under.
struct Drawn {
    plane: Plane,
    tile: Tile,
    /// Whether the cache gave it, with no pass.
    from_cache: bool,
}

/// The real engine's data contract and, when one is open, its canvas, which shows the field `engine::field` computes
/// for the sim key as it stands (`crate::real`), recomputed through the field service where the side follows it, and
/// its stain's content, the store's graph through the real assembler (`crate::real::stain`). It has no time source and
/// no trace: no frame loop, no telemetry stream.
pub struct RealSide {
    store: StateStore,
    canvas: Option<Arc<crate::real::RealCanvas>>,
    stain: Mutex<crate::real::stain::Compiler>,
    /// The service that recomputes the field when the sim key changes; none draws the one field the canvas holds.
    service: Option<FieldService>,
    /// The browser's backend behind the same trigger: no worker threads, so the tile is marched a share a frame.
    stepped: Option<crate::real::stepped::Stepped>,
    /// The tile's texel resolution `N`, as the control last set it.
    tile_n: usize,
    /// Where the field is computed: the service's tier, kept here for the cache's key.
    tier: DeviceTier,
    /// The sim key the tile is computed under: the key as it stood when the tile was last anchored. A pan or a zoom of
    /// the view leaves it, and so the tile's samples, as they are; any other edit anchors a new tile on the view.
    anchor: Option<SimConfig>,
    /// The tile the canvas draws and the plane it was computed against.
    drawn: Option<Drawn>,
    /// The computed tiles kept for a key to come back to, by sim key, address and resolution.
    cache: TileCache,
    /// The tile last followed: a frame asks for nothing again while it is the same.
    followed: Option<TileKey>,
    /// The tile the job in hand computes, and the key the job answers: a frame of that key is that tile's.
    pending: Option<(TileKey, engine::field_service::FieldKey)>,
    /// Recompute was pressed: the next request restarts the job for a key the same as the last's.
    restart: bool,
    /// The device prompt is up: no job starts or steps ([`EngineSide::hold_compute`]).
    held: bool,
    /// Why the field of the current key was not computed: the message the app shows where the figure would be. Gone
    /// where a new job starts or a frame of the key is drawn: a failure of an older key is never shown.
    failure: Option<String>,
}

impl RealSide {
    /// The real engine's state store over the explicit initial state, with no canvas and so no figure.
    pub fn new(sim: SimConfig, render: RenderState) -> Self {
        Self {
            store: StateStore::new(sim, render),
            canvas: None,
            stain: Mutex::default(),
            service: None,
            stepped: None,
            tile_n: crate::real::TILE_N,
            tier: DeviceTier::Cpu,
            anchor: None,
            drawn: None,
            cache: TileCache::default(),
            followed: None,
            pending: None,
            restart: false,
            held: false,
            failure: None,
        }
    }

    /// The real engine's state store over the explicit initial state, drawing through `canvas`.
    pub fn with_canvas(
        sim: SimConfig,
        render: RenderState,
        canvas: Arc<crate::real::RealCanvas>,
    ) -> Self {
        // The field the canvas opens on is a root tile of the start key's plane.
        let drawn = Drawn {
            plane: sim.plane.clone(),
            tile: Tile::root(canvas.shown().0[0]),
            from_cache: false,
        };
        Self {
            store: StateStore::new(sim, render),
            canvas: Some(canvas),
            stain: Mutex::default(),
            service: None,
            stepped: None,
            tile_n: crate::real::TILE_N,
            tier: DeviceTier::Cpu,
            anchor: None,
            drawn: Some(drawn),
            cache: TileCache::default(),
            followed: None,
            pending: None,
            restart: false,
            held: false,
            failure: None,
        }
    }

    /// The side following the sim key through `service`: each frame it hands the service the key and the figure's
    /// size, and draws what comes back.
    pub fn following(mut self, service: FieldService) -> Self {
        self.service = Some(service);
        self
    }

    /// The side following the sim key through the browser's backend: the same trigger and passes as
    /// [`RealSide::following`], marched on this thread a share a frame ([`EngineSide::work`]).
    pub fn following_stepped(mut self, stepped: crate::real::stepped::Stepped) -> Self {
        self.stepped = Some(stepped);
        self
    }

    /// The field service, when the side follows the key.
    pub fn service(&self) -> Option<&FieldService> {
        self.service.as_ref()
    }

    /// The sim key the tile is computed under for the view `sim`: the anchor kept while `sim` is a pan and a zoom of
    /// it, else `sim` itself, anchoring a new tile. Don't key the tile on the view: a pan would recompute samples that
    /// did not change.
    fn anchored(&mut self, sim: &SimConfig, reanchor: bool) -> SimConfig {
        let kept = self.anchor.as_ref().filter(|a| {
            !reanchor
                && SimConfig {
                    plane: a.plane.clone(),
                    ..sim.clone()
                } == **a
                && ViewMap::between(&a.plane, &sim.plane).is_some()
        });
        match kept {
            Some(anchor) => anchor.clone(),
            None => {
                self.anchor = Some(sim.clone());
                sim.clone()
            }
        }
    }

    /// The tile asked for: the root quad at the control's resolution, or the largest below it the canvas can draw.
    fn tile(&self) -> Tile {
        let max = self.canvas.as_ref().map_or(usize::MAX, |c| c.max_samples());
        Tile::root(crate::real::tile_resolution(self.tile_n, max))
    }

    /// Hands the backend, the service or the browser's stepped one, the tile's sim key and resolution, then draws what
    /// it has delivered. One trigger for both: only the backend differs.
    fn follow(&mut self) {
        if self.held {
            return;
        }
        let restart = std::mem::take(&mut self.restart);
        let view = self.store.sim().clone();
        let tile = self.tile();
        let anchor = self.anchored(&view, restart);
        let key = TileKey::new(&anchor, &tile).on(self.tier);
        let sim = tile.sim(&anchor);
        let size = tile.size();
        if restart || self.followed.as_ref() != Some(&key) {
            self.followed = Some(key.clone());
            // Recompute passes over the cache: it asks for a fresh pass, whose tile replaces the held one.
            if !restart && self.show_cached(&key, tile, &sim) {
                return;
            }
            self.pending = Some((key, FieldKey::new(&sim, size, self.tier)));
        }
        let mut started = restart;
        if let Some(service) = &self.service {
            if restart {
                service.restart(&sim, size);
            } else {
                started |= service.request(&sim, size);
            }
        }
        if let Some(stepped) = &mut self.stepped {
            if restart {
                stepped.restart(&sim, size);
            } else {
                started |= stepped.request(&sim, size);
            }
        }
        // A new job answers a new key: the last key's failure is not this one's.
        if started {
            self.failure = None;
        }
        self.deliver();
    }

    /// Draws the cached tile `key` names, if the cache holds it, and makes its key the one the backends stand at with
    /// no pass: whether it did. The job in hand for an older key is dropped, and that key asked again computes.
    fn show_cached(&mut self, key: &TileKey, tile: Tile, sim: &SimConfig) -> bool {
        let Some(canvas) = self.canvas.clone() else {
            return false;
        };
        let Some(body) = self.cache.get(key).cloned() else {
            return false;
        };
        let size = tile.size();
        if let Some(service) = &self.service {
            service.settle(sim, size);
        }
        if let Some(stepped) = &mut self.stepped {
            stepped.settle(sim, size);
        }
        self.pending = None;
        self.failure = None;
        let frame = Frame {
            key: FieldKey::new(sim, size, self.tier),
            epoch: 0,
            size,
            body,
        };
        self.draw(&canvas, frame, true);
        true
    }

    /// Sets `frame` on the canvas and what it shows as the tile drawn; logs where the canvas cannot hold it.
    fn draw(&mut self, canvas: &crate::real::RealCanvas, frame: Frame, from_cache: bool) {
        let drawn = Drawn {
            plane: frame.key.sim.plane.clone(),
            tile: Tile::root(frame.size[0]),
            from_cache,
        };
        match crate::real::Payload::of_frame(frame) {
            Ok(payload) => {
                canvas.set_payload(payload);
                self.drawn = Some(drawn);
            }
            Err(why) => self.note(
                Severity::Error,
                Source::Integrator,
                format!("the field: {why}"),
            ),
        }
    }

    /// The view's map of the drawn tile's plane, the identity where the view is no pan and zoom of it: the last
    /// picture stays where it was until the new anchor's tile replaces it.
    fn view_map(&self, drawn: &Drawn) -> ViewMap {
        ViewMap::between(&drawn.plane, &self.store.sim().plane).unwrap_or(ViewMap::identity())
    }

    /// Draws the newest frame the backend has delivered: the finest pass of the key, the older ones passed over; logs
    /// a failure.
    fn deliver(&mut self) {
        let (frames, failure) = match (&mut self.stepped, &self.service) {
            (Some(stepped), _) => (stepped.drain(), stepped.take_failure()),
            (None, Some(service)) => (service.drain(), service.take_failure()),
            (None, None) => return,
        };
        if let Some(failure) = failure {
            if self.tier == DeviceTier::Gpu {
                // The CPU is the tier below: a GPU that cannot compute the field hands it over, saying why.
                self.note(
                    Severity::Warn,
                    Source::Integrator,
                    format!("the GPU field: {failure} · computing on the CPU"),
                );
                self.set_backend(DeviceTier::Cpu);
                return;
            }
            self.failure = Some(failure.to_string());
            self.note(
                Severity::Error,
                Source::Integrator,
                format!("the field: {failure}"),
            );
        }
        // Newest first: the newest frame still current is the one drawn. The check is repeated here because the
        // frames were taken before this call and a key may have moved on since.
        let current = |frame: &engine::field_service::Frame| match (&self.stepped, &self.service) {
            (Some(stepped), _) => stepped.is_current(frame),
            (None, Some(service)) => service.is_current(frame),
            (None, None) => false,
        };
        let frame = frames.into_iter().rev().find(|f| current(f));
        let (Some(frame), Some(canvas)) = (frame, &self.canvas) else {
            return;
        };
        // Only a finished pass reaches here (a cancelled one delivers nothing), so what is kept is a whole tile.
        if let Some((key, field)) = &self.pending {
            if frame.key == *field {
                self.cache.insert(key.clone(), frame.body.clone());
            }
        }
        let canvas = Arc::clone(canvas);
        self.draw(&canvas, frame, false);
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

impl EngineSide for RealSide {
    type Engine = StateStore;

    /// The store, what the stain's compiles have come to since logged first, so the next snapshot read has it.
    fn engine(&mut self) -> &mut StateStore {
        let finished = self.compiler().finished();
        for outcome in finished {
            self.log_compiled(outcome);
        }
        &mut self.store
    }

    fn is_mock(&self) -> bool {
        false
    }

    /// The canvas, the field over the whole viewport, when one is open, in the stain as last compiled.
    fn canvas(&self) -> Option<Arc<dyn Canvas>> {
        Some(self.stained()? as Arc<dyn Canvas>)
    }

    /// The canvas, told the placement first, so it draws the field into the shown figure's rect; past `[0,1]²` the
    /// canvas background (the fill past it, REQ-GUI-180, is TASK-M8-05's).
    fn figure(&self, placement: Placement) -> Option<Arc<dyn Canvas>> {
        let canvas = self.stained()?;
        // The tile drawn is placed in the figure by the view's map of its plane.
        let placed = match &self.drawn {
            Some(drawn) => {
                crate::real::tile::tile_placement(placement, &self.view_map(drawn), &drawn.tile)
            }
            None => placement,
        };
        canvas.set_placement(placed);
        Some(Arc::new(crate::real::FigureCanvas(canvas)) as Arc<dyn Canvas>)
    }

    /// The canvas told the background, the colour the window is cleared to. The figure's size in pixels is no part of
    /// the tile: a resize re-frames it and computes nothing.
    fn figure_view(&mut self, view: FigureView) {
        if let Some(canvas) = &self.canvas {
            canvas.set_background(view.background);
        }
    }

    /// The service handed the tile's sim key as it stands, which recomputes where the key or the resolution changed;
    /// the span of the field shown is re-framed by the canvas, never a reason to compute.
    fn show_span(&mut self, _span: [f64; 4]) {
        self.follow();
    }

    fn set_tile_resolution(&mut self, n: usize) {
        self.tile_n = n;
    }

    /// The tile drawn, where the view puts it on the figure.
    fn tile_overlay(&self) -> Option<TileOverlay> {
        let drawn = self.drawn.as_ref()?;
        let rect = self.view_map(drawn).rect_in_view(drawn.tile.rect());
        Some(TileOverlay {
            rect,
            tile: drawn.tile,
            from_cache: drawn.from_cache,
            cache: CacheUse {
                tiles: self.cache.len(),
                bytes: self.cache.bytes(),
                budget: self.cache.budget(),
            },
        })
    }

    fn recompute(&mut self) {
        self.restart = true;
    }

    fn has_gpu(&self) -> bool {
        self.service.as_ref().is_some_and(FieldService::has_gpu)
    }

    fn backend(&self) -> DeviceTier {
        self.tier
    }

    /// A change of backend is a new key: the service's tier moves, the cache's key follows it, and the next frame
    /// restarts the job over the cache, so the field is computed again from the initial conditions on the new backend
    /// and kept under its own entry. Don't show a cached tile of the other backend: the switch asks for this one's.
    fn set_backend(&mut self, tier: DeviceTier) {
        let Some(service) = &self.service else {
            return;
        };
        if tier == self.tier || !service.set_tier(tier) {
            return;
        }
        self.tier = tier;
        self.restart = true;
    }

    fn hold_compute(&mut self, held: bool) {
        self.held = held;
    }

    fn cancel_compute(&mut self) {
        if let Some(service) = &self.service {
            service.cancel();
        }
        if let Some(stepped) = &mut self.stepped {
            stepped.cancel();
        }
    }

    fn failure(&self) -> Option<String> {
        self.failure.clone()
    }

    /// Whether the service has frames still to come, so the app draws on until they are in.
    fn computing(&self) -> bool {
        self.service.as_ref().is_some_and(FieldService::busy)
            || self.stepped.as_ref().is_some_and(|s| s.busy())
    }

    fn progress(&self) -> Option<(u64, u64)> {
        self.service
            .as_ref()
            .and_then(FieldService::progress)
            .or_else(|| {
                self.stepped
                    .as_ref()
                    .and_then(crate::real::stepped::Stepped::progress)
            })
    }

    fn time_source(&mut self) -> Option<&mut dyn TimeSource> {
        None
    }

    fn trace(&self) -> Option<&Trace> {
        None
    }

    fn stain_content(&self) -> Option<crate::stain::Content> {
        let drawn = self
            .canvas
            .as_ref()
            .map(|c| c.reported())
            .unwrap_or_default();
        let graph = &self.store.render().stain_graph;
        let mut content = self.compiler().content(graph, &drawn);
        content.run = self.canvas.as_ref().map(|c| c.run());
        Some(content)
    }

    /// The canvas, the field over the preview's whole rect, in the stain as last compiled: the figure's own picture.
    fn preview(&self) -> Option<Arc<dyn Canvas>> {
        self.canvas()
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

    /// The next share of the field where the backend is the browser's, and a picture of it on the canvas where a pass
    /// has finished.
    fn work(&mut self) {
        if self.held {
            return;
        }
        if let Some(stepped) = &mut self.stepped {
            stepped.step(crate::real::progress::FRAME_BUDGET);
            self.deliver();
        }
    }

    /// None: the real engine's `computeIC` and its Trajectory panel are TASK-M8-10's and TASK-M8-11's.
    fn compute_ic(&mut self, _ic: &Latent, _at: [f64; 2]) -> Option<Sample> {
        None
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

    /// The canvas, told the mock's chart and marks first, so it draws the stand-in for the chart as it stands
    /// (REQ-GUI-171), with the hover path and the tile bounds the mock draws into it.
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
