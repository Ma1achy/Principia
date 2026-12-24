//! The real engine's figure: the field `engine::field` computes, its samples' stored records uploaded and drawn
//! through the stain graph (`engine::contract::stain::view::StainView`) into the figure's rect at the placement the app
//! gives, as the mock's canvas draws its stand-in. The canvas draws the latest payload set on it
//! ([`RealCanvas::set_payload`]): `RealSide` plans the quads each frame, asks its source for those it does not hold
//! and sets the field they deliver, drawn nearest-sampled into the quad's rectangle of the figure
//! ([`RealCanvas::set_placement`]), so a texel shows as a texel; nothing here decides when to recompute, and
//! nothing does when the stain changes: an edit of the graph draws the same records another way. `field.wgsl` draws
//! the outcome palette's image of a field with no stain, what the tests hold the outcome stain's picture to.

pub mod held;
pub mod hover;
pub mod legend;
pub mod orbits;
pub mod paced;
pub mod quadtree;
pub mod stain;
pub mod web;

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use engine::contract::canvas::{Canvas, CanvasContext};
use engine::contract::legend::{drawn, Legend};
use engine::contract::render_state::{NodeId, StainGraph};
use engine::contract::sim_config::SimConfig;
use engine::contract::stain::assembled::node_source;
use engine::contract::stain::assembled::Tier;
use engine::contract::stain::chart_position;
use engine::contract::stain::view::{self, CompileError, FrameInputs, Records, Stain, StainView};
use engine::field::{measured, Field, FieldBackend, RecordBytes, Stored};
use engine::render::colour::outcome::{shown, Shown};
use engine::render::pipeline_cache::HOLD_FRESH;

use crate::stain::needs::Run;

use crate::layout::Placement;
use crate::real::stain::ReadsOf;

/// The state the real app starts on ([`crate::defaults::state`]): the chart "z_α × z_β" at 01_main.png's `z₀`, the
/// horizon 50, the kernel's default, and the playhead at the horizon. Its stain is the outcome stain, the picture the
/// app opens on.
pub fn start() -> (SimConfig, engine::contract::render_state::RenderState) {
    crate::defaults::state(
        crate::defaults::T_MAX,
        engine::presets::outcome()
            .expect("the outcome stain is a graph, as the engine's tests check"),
    )
}

/// The state every image taken from the app is taken on: [`start`]'s, the chart "z_α × z_β" untilted over its default
/// window, with the slice centre `z₀` at the origin, every slice offset 0. The capture's view is the owner's choice of
/// 20 Nov 2026 for every image taken from the app; the app's window still opens on [`start`].
pub fn capture_view() -> (SimConfig, engine::contract::render_state::RenderState) {
    let (mut sim, render) = start();
    sim.plane.z0 = [0.0; 8];
    (sim, render)
}

/// `g` with each Chart position source told the view's chart (`view`) and each Chart position colour node the view's
/// window (`window`), which its View frame reads, and the target chart's decode uniform its projection reads, from
/// `sim`, the view.
pub fn chart_position_view(
    mut g: StainGraph,
    sim: &SimConfig,
) -> (StainGraph, [u32; chart_position::UNIFORM_WORDS]) {
    use engine::contract::stain::graph::Occupant;
    let at = chart_position::view_target(sim);
    let named = |test: fn(&str) -> bool| -> Vec<NodeId> {
        g.nodes()
            .filter(|n| matches!(&n.occupant, Occupant::Named(name) if test(name)))
            .map(|n| n.id)
            .collect()
    };
    let (sources, colours) = (
        named(chart_position::is_source),
        named(chart_position::is_colour),
    );
    // A node the graph refuses keeps its params; its picture says why.
    for id in sources {
        let _ = g.set_param(id, "view", vec![f64::from(at.code)]);
    }
    for id in colours {
        let _ = g.set_param(id, "window", at.window.map(f64::from).to_vec());
    }
    (g, at.words.unwrap_or([0; chart_position::UNIFORM_WORDS]))
}

/// The samples across and up of the field the app shows.
pub const FIELD_SIZE: [usize; 2] = [64, 64];

/// The texel resolutions the quad's control offers, `N` across and up.
pub const QUAD_RESOLUTIONS: [usize; 5] = [16, 32, 64, 128, 256];

/// The engine's quad: `N × N` texels, the unit of compute and storage, every tier's `N`.
pub const QUAD_N: usize = 64;

/// The screen floor's rule: a trigger, so every quad in view splits down to one pixel a texel and the criterion decides
/// depth only below it. Don't switch to the veto: it keeps a resolved quad's texels coarse however far the view zooms
/// in, where the resolve checks only the shape and event class, and `side`'s `grow` would first need its refused-copy
/// lookup to see mirror-image addresses and its plane count to match the planner's.
pub const FLOOR: engine::quadtree::adaptive::Floor = engine::quadtree::adaptive::Floor::Trigger;

/// The decision grain: `engine::quadtree::adaptive::decide` runs on blocks of `DECISION_GRAIN × DECISION_GRAIN`
/// footprints inside each quad. It divides every `N` the quad offers.
pub const DECISION_GRAIN: usize = 8;

/// `n` at the largest of [`QUAD_RESOLUTIONS`] not above it whose field has at most `max` samples, the most a storage
/// buffer holds ([`RealCanvas::max_samples`]): a field past it would be computed and not drawn. At least the smallest.
pub fn quad_resolution(n: usize, max: usize) -> usize {
    QUAD_RESOLUTIONS
        .into_iter()
        .rev()
        .find(|&r| r <= n && r.saturating_mul(r) <= max)
        .unwrap_or(QUAD_RESOLUTIONS[0])
}

/// How many samples of a field the widest of its record buffers holds within `binding` bytes, the device's
/// `max_storage_buffer_binding_size`.
pub fn samples_held(binding: u64) -> usize {
    let widest = Records::strides(stain::TIER)
        .map(|s| s.into_iter().max().unwrap_or(1))
        .unwrap_or(1);
    usize::try_from(binding).unwrap_or(usize::MAX) / widest
}

/// What a canvas opens on where nothing has been computed: the smallest quad's samples all at the default outcome. The
/// first frame after the device prompt's OK replaces it; computing it instead would start the compute before the OK.
pub fn blank() -> Payload {
    let n = QUAD_RESOLUTIONS[0];
    let field = Field {
        size: [n; 2],
        outcomes: vec![Default::default(); n * n],
    };
    Payload::outcomes(field).expect("a blank field of the smallest quad is a valid payload")
}

/// The field of `sim`'s chart over its window, `size` samples, through `backend`: the one call the GUI makes for it.
pub fn compute(
    backend: &dyn FieldBackend,
    sim: &SimConfig,
    size: [usize; 2],
) -> Result<Field, String> {
    backend.field(sim, size).map_err(|e| e.to_string())
}

/// The blur of a picture the view has left, `size` samples across and up: a triangle's weights, their sum 1, reaching a
/// 32nd of its longer side in samples, and no further than a blur pass can. It is wide enough that no quad's detail
/// reads as current, and narrow enough that the basins stay where they are.
fn stale_blur(size: [u32; 2]) -> Vec<f32> {
    let reach =
        (size[0].max(size[1]) / 32).clamp(1, engine::render::compositor::MAX_TAPS as u32 - 1);
    let sum = ((reach + 1) * (reach + 1)) as f32;
    (0..=reach).map(|k| (reach + 1 - k) as f32 / sum).collect()
}

/// A field as it is drawn: its samples' records, as the GPU reads them, and the read side's values to read them at.
#[derive(Clone, Debug)]
pub struct Payload {
    /// The field.
    pub field: Field,
    /// Its records.
    pub bytes: RecordBytes,
    /// Each sample's steps in the interval that ends at the landing, one u32 a sample, where every copy's are known.
    pub steps: Option<Vec<u8>>,
    /// The read side's values.
    pub inputs: FrameInputs,
    /// What the records do not hold, for the Problems pane; none where they are the field's own.
    pub note: Option<String>,
    /// What the records provide a node.
    pub run: Run,
    /// The records as stored, to measure a field's range over; none where they hold the outcomes alone. Copy 0's.
    pub stored: Option<Arc<Stored>>,
    /// The supersampling copies `bytes` holds, copy-major, each a whole field's records; `field` and `stored` are copy
    /// 0's, so what reads the picture's outcomes (the lines' ground, the contours, the hover) reads the centres.
    pub copies: u32,
    /// The side's count of the pictures it presented, 0 for any other payload.
    pub serial: u64,
    /// The checkerboard's hold the picture is drawn under ([`held`]); `None`, every texel shaded afresh.
    pub hold: Option<Arc<held::PictureHold>>,
    /// What its records were marched with, whatever the playhead ([`Payload::marched`]); none where that is not known.
    pub march: Option<Arc<SimConfig>>,
}

/// The note on records that hold an outcome alone.
pub const OUTCOMES_ONLY: &str =
    "note: these records hold each sample's outcome alone; every other field reads 0";

/// The note on stored records' FTLE: the CPU field marches no shadow beside its samples, and a regularised pair has no
/// shadow on any path (`kernel::regularisation::interval::Regulariser::CO_MARCH`).
pub const NO_FTLE: &str =
    "note: no FTLE in these records: the CPU field marches no shadow, and a regularised pair \
                           has none until its shadow's joint step is built";

/// The read side's values, `read` its `dt_macro`, `delta_0` and `delta_sync` and `counts` its `n_renorm` and
/// `horizon_steps`, the masses those of the first record in `ic`: wrong past the first sample on a chart
/// that moves the masses.
// The plan is unclear here; chose the first sample's masses because the read side takes one set a draw.
fn inputs(read: [f32; 3], counts: [u32; 2], ic: &[u8]) -> FrameInputs {
    let masses = [0, 1, 2].map(|k| {
        ic.get(4 * k..4 * k + 4)
            .and_then(|b| b.try_into().ok())
            .map_or(0.0, f32::from_le_bytes)
    });
    FrameInputs {
        ensemble: 0,
        // Absent: the canonical quiet NaN, as the prelude tests for it.
        ensemble_spread: f32::from_bits(0x7fc0_0000),
        masses,
        dt_macro: read[0],
        delta_0: read[1],
        delta_sync: read[2],
        n_renorm: counts[0],
        horizon_steps: counts[1],
    }
}

impl Payload {
    /// It, marched with `sim`: two payloads of one march are its landings at two playheads. The horizon is left out, the
    /// one thing the playhead moves; everything else the march reads is in, or records of two physics pass for one run.
    pub fn marched(mut self, sim: &SimConfig) -> Self {
        let mut march = sim.keyed();
        march.horizon.t = 0.0;
        self.march = Some(Arc::new(march));
        self
    }

    /// What the copies of a picture are as the canvas draws them, resolved: `bodies[k]` is copy `k`'s, every one the
    /// same field's size. Refused for no copy or copies of different sizes.
    pub fn of_bodies(bodies: Vec<engine::field_service::Body>) -> Result<Self, String> {
        let mut bodies = bodies.into_iter();
        let mut payload = Self::of_body(bodies.next().ok_or("a picture with no copy")?)?;
        for body in bodies {
            let copy = Self::of_body(body)?;
            if copy.field.size != payload.field.size {
                return Err(format!(
                    "a copy of {:?} samples beside a picture of {:?}",
                    copy.field.size, payload.field.size
                ));
            }
            payload.bytes.simstate.extend(copy.bytes.simstate);
            payload.bytes.word.extend(copy.bytes.word);
            payload.bytes.ic.extend(copy.bytes.ic);
            payload.steps = payload.steps.zip(copy.steps).map(|(mut a, b)| {
                a.extend(b);
                a
            });
            payload.copies += 1;
        }
        Ok(payload)
    }

    /// What a body of samples is as the canvas draws it.
    pub fn of_body(body: engine::field_service::Body) -> Result<Self, String> {
        use engine::field_service::Body;
        match body {
            Body::Stored(stored) => Ok(Self::stored(stored)),
            Body::Outcomes { field, why } => {
                let mut p = Self::outcomes(field)?;
                p.note = Some(format!("{OUTCOMES_ONLY} ({why})"));
                Ok(p)
            }
        }
    }

    /// The field with its own records, read at the values they were stored at.
    pub fn stored(stored: Stored) -> Self {
        let bytes = stored.bytes();
        let r = stored.read;
        let inputs = inputs(
            [r.dt_macro, r.delta_0, r.delta_sync],
            [r.n_renorm, r.horizon_steps],
            &bytes.ic,
        );
        Self {
            // The records' own tier, not their layout's (the full tier's): the CPU march keeps no shadow.
            run: Run {
                tier: Tier {
                    has_ftle: false,
                    has_word: true,
                },
                ensemble: inputs.ensemble != 0,
            },
            inputs,
            field: stored.field.clone(),
            bytes,
            steps: stored
                .steps
                .as_ref()
                .map(|s| s.iter().flat_map(|n| n.to_le_bytes()).collect()),
            note: Some(NO_FTLE.to_owned()),
            stored: Some(Arc::new(stored)),
            copies: 1,
            serial: 0,
            hold: None,
            march: None,
        }
    }

    /// `field` with records that hold its outcomes and nothing else, for a backend that keeps none: the synthetic
    /// payload harness's, fresh but for `state` and `detail`.
    pub fn outcomes(field: Field) -> Result<Self, String> {
        let n = u32::try_from(field.outcomes.len()).map_err(|e| e.to_string())?;
        let grid = engine::synthetic::row(n)?;
        let mut set = engine::synthetic::Synthetic::flat(grid, 0);
        for (i, o) in (0..n).zip(&field.outcomes) {
            set.sample(i).state(o.state).detail(o.detail);
        }
        let b = set.bytes_at(stain::TIER.has_ftle);
        let bytes = RecordBytes {
            simstate: b.simstate,
            word: b.word,
            ic: b.ic,
        };
        Ok(Self {
            // The default Δ_sync, not 0: with τ = 0 too, the read side's `t·τ/Δ_sync` would be 0/0.
            inputs: inputs(
                [0.0, 0.0, engine::time_coordinate::sync_quantum() as f32],
                [0, 0],
                &bytes.ic,
            ),
            field,
            bytes,
            steps: None,
            note: Some(OUTCOMES_ONLY.to_owned()),
            run: Run {
                tier: Tier {
                    has_ftle: false,
                    has_word: false,
                },
                ensemble: false,
            },
            stored: None,
            copies: 1,
            serial: 0,
            hold: None,
            march: None,
        })
    }
}

/// The field of `sim`'s chart over its window with its records, `size` samples, through `backend`: computed once. A
/// backend that keeps no records has its outcomes alone drawn, and says so.
pub fn payload(
    backend: &dyn FieldBackend,
    sim: &SimConfig,
    size: [usize; 2],
) -> Result<Payload, String> {
    match backend.stored(sim, size) {
        Ok(stored) => Ok(Payload::stored(stored).marched(sim)),
        Err(why) => {
            let mut p = Payload::outcomes(compute(backend, sim, size)?)?;
            p.note = Some(format!("{OUTCOMES_ONLY} ({why})"));
            Ok(p)
        }
    }
}

/// The stain view, which every draw of a frame is painted by, and what it was last told.
struct View {
    /// Which payload's records the view holds.
    shown: u64,
    view: StainView,
    /// The graph last shown.
    graph: Option<StainGraph>,
    /// The stain last asked for, with its nodes' ids.
    asked: Option<(Vec<NodeId>, Stain)>,
    /// The params it holds, by node and name.
    params: BTreeMap<(NodeId, String), Vec<f64>>,
    /// The params not yet the drawn picture's, to ask again.
    waiting: BTreeMap<(NodeId, String), Vec<f64>>,
    /// The fragment key of the graph last shown.
    key: Option<u64>,
    /// The current pipeline's WGSL, with the cache's generation it was taken at.
    source: Option<(u64, Arc<str>)>,
    /// The reads the graph shown was written with.
    reads: Option<ReadsOf>,
    /// Each field's measured range over the records, once measured.
    measured: HashMap<String, Option<[f64; 2]>>,
    /// The measured range written into each node that takes one.
    ranges: BTreeMap<NodeId, [f64; 2]>,
    /// The picture last shaded, by its serial, and what its colours were shaded under: what a hold keeps.
    coloured: Option<(u64, Shading)>,
    /// The serial of the picture whose hold is in force, and its classes as set (one plane).
    held: Option<(u64, Vec<u8>)>,
    /// The control's: a hold set again only where its classes differ, whatever picture it is of.
    #[cfg(test)]
    hold_by_classes: bool,
    /// Whether the graph last shown reads the Chazy fields.
    chazy: bool,
}

/// What a texel's colour depends on besides its record and the read side's values: another of any, and a colour the
/// layer kept is no longer the one the stain would give. A measured range is not in it: a kept colour keeps the range
/// of its own landing, as it keeps its landing.
#[derive(Clone, Debug, PartialEq)]
struct Shading {
    graph: StainGraph,
    generation: u64,
    background: [u8; 3],
    projection: [u32; chart_position::UNIFORM_WORDS],
}

/// What a test breaks of the measured ranges' writes.
#[cfg(test)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum RangesBroken {
    #[default]
    Nothing,
    /// No range is written.
    WritesNone,
    /// A range is written by the uniform's name, `u_range`, into every node declaring one, whatever the node needs.
    ByName,
}

impl View {
    /// Holds `payload`'s records, the `shown`th, of the size the view was built for. The graph is shown afresh: a
    /// range measured over the old records is not the new ones'.
    fn load(&mut self, payload: &Payload, shown: u64) -> Result<(), String> {
        let RecordBytes { simstate, word, ic } = &payload.bytes;
        self.view.set_records(Records {
            simstate,
            word,
            ic,
            steps: payload.steps.as_deref(),
        })?;
        self.view.set_inputs(payload.inputs);
        self.measured.clear();
        self.graph = None;
        self.shown = shown;
        Ok(())
    }

    /// Shows `g`: asks for its stain where its nodes, occupants or wires changed, and sets each param that did. Nothing
    /// where `g` is the graph shown.
    fn show(
        &mut self,
        g: &StainGraph,
        reads: &ReadsOf,
        stored: Option<&Stored>,
        #[cfg(test)] broken: RangesBroken,
    ) -> Result<(), String> {
        let same_reads = self.reads.as_ref().is_some_and(|r| Arc::ptr_eq(r, reads));
        if self.graph.as_ref() == Some(g) && same_reads {
            return Ok(());
        }
        self.key = crate::stain::catalogue::key(g);
        let lowered = g.keyed().map_err(|e| e.to_string())?;
        if self.asked.as_ref() != Some(&lowered) {
            let keys: Vec<view::NodeKey> = lowered.0.iter().map(|id| u64::from(id.0)).collect();
            self.view
                .set_stain(&lowered.1, &keys)
                .map_err(|e| e.to_string())?;
            self.asked = Some(lowered);
        }
        let texts: Vec<String> = g
            .nodes()
            .filter_map(|n| node_source(n.kind, &n.occupant).ok().flatten())
            .collect();
        self.chazy = engine::field::chazy::wanted(texts.iter().map(String::as_str));
        self.waiting.clear();
        for n in g.nodes() {
            // The block as the node is made: a baked uniform is part of the code, so the key says it, and a measured
            // range its curve does not read has no member to write.
            for u in g.block(n.id).map_err(|e| e.to_string())? {
                let value = n.params.get(&u.name).unwrap_or(&u.default).clone();
                self.waiting.insert((n.id, u.name), value);
            }
        }
        self.ranges.clear();
        for n in g.nodes() {
            let Some(Some(read)) = reads.get(&stain::read_key(g, n)) else {
                continue;
            };
            let Some(target) = &read.range else { continue };
            // A map that reads its wire takes the wired field's own range, any other its view's.
            let (key, field, raw) = match &target.field {
                Some(f) => (f.clone(), f.clone(), false),
                None => match engine::contract::stain::describe::wired_field(g, n.id) {
                    Some(f) => (format!("{f} raw"), f, true),
                    None => continue,
                },
            };
            let measured = self.measured.entry(key).or_insert_with(|| {
                stored.and_then(|s| {
                    if raw {
                        s.measured_raw(&field)
                    } else {
                        s.measured(&field)
                    }
                })
            });
            if let Some(range) = *measured {
                self.waiting
                    .insert((n.id, target.uniform.clone()), range.to_vec());
                self.ranges.insert(n.id, range);
            }
        }
        #[cfg(test)]
        self.break_ranges(g, broken);
        self.reads = Some(Arc::clone(reads));
        self.graph = Some(g.clone());
        self.settle();
        Ok(())
    }

    /// Gives the records held, `payload`'s, their Chazy fields where the graph shown reads them, compared with those of
    /// `previous`. Records that hold outcomes alone get none, and the stain says so.
    fn measure_chazy(&mut self, payload: &Payload, previous: &Previous) -> Result<(), String> {
        if !self.chazy || payload.stored.is_none() || self.view.has_chazy() {
            return Ok(());
        }
        let late: Vec<bool> = payload.hold.as_ref().map_or(Vec::new(), |h| {
            h.classes
                .iter()
                .map(|&c| u32::from(c) != HOLD_FRESH)
                .collect()
        });
        self.view.set_chazy(&engine::field::chazy::lane_since(
            &payload.bytes,
            &engine::field::chazy::Before {
                playhead: previous.playhead.map(|p| &p.bytes),
                late_playhead: previous.late_playhead.map(|p| &p.bytes),
                late: &late,
            },
        ))
    }

    /// The ranges' writes broken as `broken` says.
    #[cfg(test)]
    fn break_ranges(&mut self, g: &StainGraph, broken: RangesBroken) {
        use engine::contract::stain::describe::UniformType;
        match broken {
            RangesBroken::Nothing => {}
            RangesBroken::WritesNone => {
                for (id, _) in std::mem::take(&mut self.ranges) {
                    let held = g.uniforms(id).unwrap_or_default();
                    for u in held {
                        if let Some(n) = g.node(id) {
                            let value = n.params.get(&u.name).unwrap_or(&u.default).clone();
                            self.waiting.insert((id, u.name), value);
                        }
                    }
                }
            }
            RangesBroken::ByName => {
                let Some(&range) = self.ranges.values().next() else {
                    return;
                };
                for n in g.nodes() {
                    for u in g.uniforms(n.id).unwrap_or_default() {
                        if u.ty == UniformType::Vec2 && u.name == "u_range" {
                            self.waiting.insert((n.id, u.name), range.to_vec());
                            self.ranges.insert(n.id, range);
                        }
                    }
                }
            }
        }
    }

    /// The WGSL the current pipeline was compiled from, the very text: taken again only when the pipeline changes.
    fn source(&mut self) -> Option<Arc<str>> {
        let cache = self.view.cache();
        let generation = cache.generation();
        if self.source.as_ref().map(|(g, _)| *g) != Some(generation) {
            let text = cache.current().map(|c| Arc::<str>::from(c.source()));
            self.source = text.map(|t| (generation, t));
        }
        self.source.as_ref().map(|(_, t)| Arc::clone(t))
    }

    /// Whether the stain last asked for is still compiling.
    fn compiling(&mut self) -> bool {
        let Some((_, asked)) = &self.asked else {
            return false;
        };
        // A superseded compile may still be with the worker after the stain asked for was found compiled.
        let cache = self.view.cache();
        cache.in_flight() > 0 && cache.rendered() != Some(asked)
    }

    /// Puts `payload`'s hold in force for the next shading, under `shading`: its classes as they are where the layer
    /// holds the colours of the picture they keep (it shaded that one last, under the same shading), else with every kept
    /// texel shaded a landing behind. A hold already in force is kept until the shading changes under it.
    fn hold(&mut self, payload: &Payload, shading: &Shading) -> Result<(), String> {
        let Some(hold) = &payload.hold else {
            if self.held.take().is_some() {
                self.view.set_hold(None)?;
            }
            return Ok(());
        };
        let layer_holds = |after: u64| {
            self.coloured
                .as_ref()
                .is_some_and(|(serial, under)| *serial == after && under == shading)
        };
        let classes = match &self.held {
            Some((serial, _)) if *serial == payload.serial => {
                if layer_holds(payload.serial) {
                    return Ok(());
                }
                held::unkept(&hold.classes)
            }
            _ if layer_holds(hold.after) => hold.classes.clone(),
            _ => held::unkept(&hold.classes),
        };
        // Don't skip on the classes alone: another picture with the same classes is shaded behind under its own
        // landing's inputs, and two same-parity landings with no colour kept have the same classes.
        let same = self.held.as_ref() == Some(&(payload.serial, classes.clone()));
        #[cfg(test)]
        let same =
            same || (self.hold_by_classes && self.held.as_ref().map(|(_, c)| c) == Some(&classes));
        if same {
            return Ok(());
        }
        let planes = self.view.copies() as usize;
        let all: Vec<u8> = classes
            .iter()
            .copied()
            .cycle()
            .take(classes.len() * planes)
            .collect();
        self.view.set_hold(Some((&all, Some(hold.behind))))?;
        self.held = Some((payload.serial, classes));
        Ok(())
    }

    /// Sets each param waiting that differs from the one held; one refused waits on. While the stain compiles all wait,
    /// and after it failed the failing nodes': the picture still drawn is the last valid one's, whose nodes may declare
    /// params of the same names.
    fn settle(&mut self) {
        if self.compiling() {
            return;
        }
        let errors = self.view.errors();
        let failed = |id: NodeId| {
            errors.iter().any(|e| match e {
                CompileError::Node { key, .. } => *key == u64::from(id.0),
                CompileError::Stain(_) => true,
            })
        };
        for ((id, name), value) in std::mem::take(&mut self.waiting) {
            let held = self.params.get(&(id, name.clone()));
            if held == Some(&value) {
                continue;
            }
            if failed(id) {
                self.waiting.insert((id, name), value);
                continue;
            }
            match self.view.set_param(u64::from(id.0), &name, &value) {
                Ok(_) => {
                    self.params.insert((id, name), value);
                }
                Err(_) => {
                    self.waiting.insert((id, name), value);
                }
            }
        }
    }
}

/// The views of one target format, most recently drawn first. One per field size and copies, as a view's are fixed: the
/// last two drawn each keep theirs, so a quad swapped back to a size already drawn only re-uploads its records
/// and compiles nothing.
struct Views {
    format: wgpu::TextureFormat,
    views: Vec<View>,
    /// The whole picture last drawn in a graph that reads the Chazy fields, and the last at the playhead before it, which
    /// say whose class changed. Not each view's own: a view of another size may have drawn the playhead between.
    playheads: [Option<Arc<Payload>>; 2],
}

/// What a test breaks of the choice of the playhead before.
#[cfg(test)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum PlayheadsBroken {
    #[default]
    Nothing,
    /// Another march's picture is compared.
    AnyMarch,
    /// The playhead is told by its tick.
    ByTick,
    /// A picture with texels a landing behind is kept and compared as a whole one.
    CheckeredAsWhole,
}

/// The pictures whose samples a picture's are compared with.
#[derive(Default)]
struct Previous<'a> {
    /// The last whole one at another playhead than the picture's.
    playhead: Option<&'a Payload>,
    /// The last whole one at another playhead than the landing before the picture's, which the texels behind stand on.
    late_playhead: Option<&'a Payload>,
}

/// Steps `playheads` to `payload`, drawn where the graph `reads` the Chazy fields, and gives the pictures to compare it
/// with. Nothing is kept for a graph that reads none, or records that hold outcomes alone. Don't keep a picture with
/// texels a landing behind: the next would be compared across one landing at half its texels and two at the rest.
fn step_playheads<'a>(
    playheads: &'a mut [Option<Arc<Payload>>; 2],
    payload: &Arc<Payload>,
    reads: bool,
    #[cfg(test)] broken: PlayheadsBroken,
) -> Previous<'a> {
    if !reads || payload.stored.is_none() {
        *playheads = [None, None];
        return Previous::default();
    }
    let at = |p: &Payload| {
        #[cfg(test)]
        if broken == PlayheadsBroken::ByTick {
            return Some(p.inputs.horizon_steps);
        }
        p.stored.as_ref().map(|s| s.landing())
    };
    let whole = payload.hold.is_none();
    #[cfg(test)]
    let whole = whole || broken == PlayheadsBroken::CheckeredAsWhole;
    if whole {
        // By the time drawn, not by the bytes: a finer level at the same playhead is no step in time.
        if playheads[0].as_ref().is_some_and(|l| at(l) != at(payload)) {
            playheads[1] = playheads[0].take();
        }
        playheads[0] = Some(Arc::clone(payload));
    }
    let playheads = &*playheads;
    let before = |landing: Option<u32>| {
        let last = playheads.iter().flatten().find(|p| at(p) != landing)?;
        // After an edit of the physics a changed class would be the edit's, not time's.
        let one_march = last.march.is_some() && last.march == payload.march;
        #[cfg(test)]
        let one_march = one_march || broken == PlayheadsBroken::AnyMarch;
        one_march.then_some(&**last)
    };
    let now = at(payload);
    Previous {
        playhead: before(now),
        late_playhead: (!whole)
            .then(|| before(now.map(|k| k.saturating_sub(1))))
            .flatten(),
    }
}

/// How many views are kept.
const KEPT_VIEWS: usize = 2;

/// What [`RealCanvas::scalars`] read of a payload: its number, its serial ([`Payload::serial`]) and the quantities.
struct ReadScalars {
    of: u64,
    serial: u64,
    scalars: Option<crate::side::FigureScalars>,
}

/// The legend kept ([`RealCanvas::legend`]): the samples classed in the graph last drawn over the field shown, with
/// its measured ranges; and the legend of the last view of them.
#[derive(Default)]
struct KeptLegend {
    classified: Option<(ClassedOf, drawn::Classified)>,
    legend: Option<(LegendView, Legend)>,
}

/// What a legend of classed samples is weighed by: the placement, the figure counted and its own systems.
type LegendView = (Placement, Option<legend::Counted>, Option<legend::Systems>);

/// What samples are classed from: the graph drawn, the payload shown and the measured ranges.
type ClassedOf = (StainGraph, u64, BTreeMap<NodeId, [f64; 2]>);

/// The real engine's canvas: its device, and the field's records drawn on it through the stain. The field it draws is
/// the latest set ([`RealCanvas::set_payload`]), taken by the next draw.
pub struct RealCanvas {
    context: CanvasContext,
    /// The payload drawn, and how many have been drawn: the count tells a view its records are old.
    payload: Mutex<(u64, Arc<Payload>)>,
    /// The payload set and not yet taken by a draw.
    pending: Mutex<Option<Arc<Payload>>>,
    /// The views, built on first use for the first target format drawn on.
    view: Mutex<Option<Views>>,
    /// The graph the next draws show.
    stain: Mutex<StainGraph>,
    /// The target chart's decode uniform Chart position's projection reads.
    projection: Mutex<[u32; chart_position::UNIFORM_WORDS]>,
    /// What its shaders read, as the compiler last read them.
    reads: Mutex<ReadsOf>,
    /// The placement of the placed figure's next draw.
    placement: Mutex<Placement>,
    /// The canvas background, 8-bit sRGB: the colour the window is cleared to.
    background: Mutex<[u8; 3]>,
    /// The payload is a picture the view has left, drawn blurred.
    stale: AtomicBool,
    /// What the last draw reported.
    drawn: Mutex<stain::Drawn>,
    /// The legend last built, and what it was built from.
    legend: Mutex<KeptLegend>,
    /// Whether, since [`RealCanvas::drew_compiling`] was last asked, a draw kept the last valid picture for a compile or
    /// another graph was set.
    drew_compiling: AtomicBool,
    /// The quantities last read from a whole payload's records.
    scalars: Mutex<Option<ReadScalars>>,
    /// How often the records were read for them.
    #[cfg(test)]
    pub(crate) scalars_read: std::sync::atomic::AtomicU64,
    /// The control's: every compile waited for and drawn, whatever was asked since.
    #[cfg(test)]
    pub(crate) completion_order: AtomicBool,
    /// The control's: a picture's hold set again only where its classes differ from the last's.
    #[cfg(test)]
    pub(crate) hold_by_classes: AtomicBool,
    /// The control's: a picture with texels a landing behind is read for the contours as a whole one.
    #[cfg(test)]
    pub(crate) contours_the_checker: AtomicBool,
    /// The control's: the measured ranges' writes broken.
    #[cfg(test)]
    pub(crate) ranges_broken: Mutex<RangesBroken>,
    /// How the choice of the playhead before is broken.
    #[cfg(test)]
    pub(crate) playheads_broken: Mutex<PlayheadsBroken>,
}

impl RealCanvas {
    /// [`RealCanvas::of`] `field`'s outcomes alone ([`Payload::outcomes`]).
    pub fn open(field: &Field) -> Result<Self, String> {
        Self::of(Payload::outcomes(field.clone())?)
    }

    /// Opens a device (`crate::device::open`, its backend `PRIN_GPU_BACKEND`'s) for `payload`.
    pub fn of(payload: Payload) -> Result<Self, String> {
        Ok(Self::on(crate::device::open("gui real canvas")?, payload))
    }

    /// The canvas on the open device `context`, drawing `payload` in the outcome stain until another is set.
    pub fn on(context: CanvasContext, payload: Payload) -> Self {
        Self {
            context,
            payload: Mutex::new((0, Arc::new(payload))),
            pending: Mutex::new(None),
            view: Mutex::new(None),
            stain: Mutex::new(start().1.stain_graph),
            projection: Mutex::new([0; chart_position::UNIFORM_WORDS]),
            reads: Mutex::default(),
            placement: Mutex::new(Placement::IDENTITY),
            background: Mutex::new(crate::device::default_background()),
            stale: AtomicBool::new(false),
            drawn: Mutex::default(),
            legend: Mutex::default(),
            drew_compiling: AtomicBool::new(false),
            scalars: Mutex::default(),
            #[cfg(test)]
            scalars_read: Default::default(),
            #[cfg(test)]
            completion_order: Default::default(),
            #[cfg(test)]
            hold_by_classes: Default::default(),
            #[cfg(test)]
            contours_the_checker: Default::default(),
            #[cfg(test)]
            ranges_broken: Mutex::default(),
            #[cfg(test)]
            playheads_broken: Mutex::default(),
        }
    }

    /// The next draws show the graph `g`: the same records, drawn another way. A new one counts as drawn compiling
    /// ([`RealCanvas::drew_compiling`]), since the draw that finds it so comes after the frame that sets it.
    pub fn set_stain(&self, g: StainGraph) {
        let mut stain = self.stain.lock().expect("the stain lock");
        if *stain != g {
            self.drew_compiling.store(true, Ordering::SeqCst);
            *stain = g;
        }
    }

    /// The next draws give Chart position's projection the target chart's decode uniform `words`.
    pub fn set_projection(&self, words: [u32; chart_position::UNIFORM_WORDS]) {
        *self.projection.lock().expect("the projection lock") = words;
    }

    /// The next draws write each measured range by `reads`.
    pub fn set_reads(&self, reads: ReadsOf) {
        *self.reads.lock().expect("the reads lock") = reads;
    }

    /// How many samples a field may have to be drawn: the most one of its record buffers can bind on this device.
    pub fn max_samples(&self) -> usize {
        samples_held(self.context.device.limits().max_storage_buffer_binding_size)
    }

    /// The tallest layer the device draws, in rows: a picture's rows times its copies must fit.
    pub fn max_rows(&self) -> usize {
        self.context.device.limits().max_texture_dimension_2d as usize
    }

    /// The next draws show `payload`, a newer pass of the field: swapped in whole, never drawn half way.
    pub fn set_payload(&self, payload: Payload) {
        *self.pending.lock().expect("the pending lock") = Some(Arc::new(payload));
        self.stale.store(false, Ordering::SeqCst);
    }

    /// The draws show the payload blurred, until the next is set: it is no picture of the view.
    pub fn set_stale(&self) {
        self.stale.store(true, Ordering::SeqCst);
    }

    /// Whether the draws show the payload blurred.
    pub fn stale(&self) -> bool {
        self.stale.load(Ordering::SeqCst)
    }

    /// The payload the draws show, taking a newer one set since, and how many have been shown.
    pub(crate) fn current(&self) -> (u64, Arc<Payload>) {
        let mut shown = self.payload.lock().expect("the payload lock");
        if let Some(next) = self.pending.lock().expect("the pending lock").take() {
            *shown = (shown.0 + 1, next);
        }
        (shown.0, Arc::clone(&shown.1))
    }

    /// The size of the field the draws show, `[w, h]` samples, and how many payloads have been shown.
    pub fn shown(&self) -> ([usize; 2], u64) {
        let (n, payload) = self.current();
        (payload.field.size, n)
    }

    /// The field's samples as 8-bit sRGB RGBA, rows from the top, with their size: what the lines over the figure read.
    pub fn ground(&self) -> ([usize; 2], Vec<u8>) {
        let payload = self.current().1;
        (payload.field.size, payload.field.rgba8())
    }

    /// The quantities of the field's samples a contour at the playhead reads, from the records drawn: which payload they
    /// are of, the field's size, the names and each name's samples (rows from the bottom), the rectangle unset. `None` where the records
    /// hold outcomes alone. Read once a payload.
    ///
    /// A picture with texels a landing behind is not read: the last whole one's quantities stand, `None` where it was of
    /// other cells ([`held::PictureHold::whole`]) or was not read.
    pub fn scalars(&self) -> Option<crate::side::FigureScalars> {
        let (id, payload) = self.current();
        let mut read = self.scalars.lock().expect("the scalars lock");
        let hold = payload.hold.as_ref();
        #[cfg(test)]
        let hold = hold.filter(|_| !self.contours_the_checker.load(Ordering::SeqCst));
        if let Some(hold) = hold {
            return read
                .as_ref()
                .filter(|r| Some(r.serial) == hold.whole)
                .and_then(|r| r.scalars.clone());
        }
        if read.as_ref().is_none_or(|r| r.of != id) {
            #[cfg(test)]
            self.scalars_read.fetch_add(1, Ordering::SeqCst);
            *read = Some(ReadScalars {
                of: id,
                serial: payload.serial,
                scalars: Self::read_scalars(id, &payload),
            });
        }
        read.as_ref().and_then(|r| r.scalars.clone())
    }

    fn read_scalars(id: u64, payload: &Payload) -> Option<crate::side::FigureScalars> {
        let stored = payload.stored.as_ref()?;
        let at = |f: fn(&engine::field::Record) -> f64| -> Vec<f64> {
            stored.records.iter().map(f).collect()
        };
        let mut columns = vec![
            at(|r| f64::from(r.ic.K_0) + f64::from(r.ic.V_0)),
            at(|r| f64::from(r.ic.K_0)),
            at(|r| f64::from(r.ic.V_0)),
            at(|r| f64::from(r.ic.virial_ratio)),
            at(|r| f64::from(r.ic.m0)),
            at(|r| f64::from(r.ic.m1)),
            at(|r| f64::from(r.ic.m2)),
            at(|r| f64::from(r.ic.rho_mag)),
            at(|r| f64::from(r.ic.lambda_mag)),
            at(|r| f64::from(r.ic.r_min_pair_0)),
        ];
        let read: Vec<_> = stored
            .records
            .iter()
            .map(|r| r.read(&stored.read))
            .collect();
        // A sample that decoded to no system has no end, state or drift to draw a line through.
        let ended = |name: &str| -> Vec<f64> {
            read.iter()
                .zip(&payload.field.outcomes)
                .map(|(s, o)| match measured::scalar(s, name) {
                    Some(x) if shown(o.state, o.detail, false) != Shown::DecodeFailed => {
                        f64::from(x)
                    }
                    _ => f64::NAN,
                })
                .collect()
        };
        let tick = f64::from(stored.read.dt_macro);
        columns.extend([
            ended("t_end_step").into_iter().map(|t| t * tick).collect(),
            ended("state"),
            ended("d_min"),
            ended("energy_drift"),
        ]);
        Some(crate::side::FigureScalars {
            id,
            // Where the quad is on the figure is the side's to say.
            rect: [0.0; 4],
            size: payload.field.size,
            names: vec![
                "E", "K", "U", "virial", "m1", "m2", "m3", "rho", "lambda", "r_min", "t_end",
                "state", "d_min", "drift",
            ],
            columns: Arc::new(columns),
        })
    }

    /// The field the draws show: the tests'.
    #[cfg(test)]
    pub(crate) fn drawn_field(&self) -> Field {
        self.current().1.field.clone()
    }

    /// The copies the draws resolve and their records' bytes, copy-major: the tests'.
    #[cfg(test)]
    pub(crate) fn drawn_copies(&self) -> (u32, RecordBytes) {
        let payload = self.current().1;
        (payload.copies, payload.bytes.clone())
    }

    /// What the records provide a node.
    pub fn run(&self) -> Run {
        self.current().1.run
    }

    /// The inputs the texels a landing behind are shaded under, as the view's hold has them: the tests'.
    #[cfg(test)]
    pub(crate) fn held_behind(&self) -> Option<FrameInputs> {
        let view = self.view.lock().expect("the view lock");
        view.as_ref()?.views.first()?.view.hold()?.behind
    }

    /// The value the view holds of node `id`'s param `name`: the tests'.
    #[cfg(test)]
    pub(crate) fn held(&self, id: NodeId, name: &str) -> Option<Vec<f64>> {
        let view = self.view.lock().expect("the view lock");
        let v = view.as_ref()?.views.first()?;
        v.params.get(&(id, name.to_owned())).cloned()
    }

    /// The placed figure's next draw puts the field at `placement` in its viewport.
    pub fn set_placement(&self, placement: Placement) {
        *self.placement.lock().expect("the placement lock") = placement;
    }

    /// The placement the placed figure's next draw puts the field at.
    pub fn placement(&self) -> Placement {
        *self.placement.lock().expect("the placement lock")
    }

    /// The canvas background the next draws use, 8-bit sRGB.
    pub fn set_background(&self, background: [u8; 3]) {
        *self.background.lock().expect("the background lock") = background;
    }

    /// The legend of what the draws show: the graph the last draw drew over the field shown, each sample weighted by
    /// the pixels of `counted` the placed draw takes from it, a repeat of another cell's systems nothing
    /// ([`legend::weights`]). The samples are classed again only
    /// when the graph, the field or a measured range changes, and only once a draw has drawn that graph: while a stain
    /// compiles or fails, the picture is the last that drew and so is its legend. None before any draw.
    pub fn legend(
        &self,
        counted: Option<legend::Counted>,
        systems: Option<legend::Systems>,
    ) -> Legend {
        // The payload last drawn, never one set since: don't take it with `current`, or the legend runs a frame ahead
        // of the picture beside it.
        let (shown, payload) = {
            let drawn = self.payload.lock().expect("the payload lock");
            (drawn.0, Arc::clone(&drawn.1))
        };
        let graph = self.stain.lock().expect("the stain lock").clone();
        let report = self.drawn.lock().expect("the drawn lock").clone();
        let settled = report.key.is_some()
            && report.key == crate::stain::catalogue::key(&graph)
            && !report.compiling
            && report.problems.is_empty();
        let mut kept = self.legend.lock().expect("the legend lock");
        let of = (graph, shown, report.ranges);
        // The plan is unclear here; chose the centre copy's classes at E > 0 because a texel draws its copies' mean
        // colour, which is no one class, and the payload's field holds the centre copy's outcomes alone.
        if settled && kept.classified.as_ref().is_none_or(|(k, _)| *k != of) {
            let classified = drawn::classify(&drawn::Frame {
                graph: &of.0,
                field: &payload.field,
                records: payload.stored.as_deref(),
                ranges: &of.2,
                horizon_steps: payload.inputs.horizon_steps,
                bar_samples: legend::BAR_SAMPLES,
            });
            kept.classified = Some((of, classified));
            kept.legend = None;
        }
        let Some(((_, classed, _), classified)) = &kept.classified else {
            return Legend::default();
        };
        // A stain still compiling or failed is drawn as the last that drew, over the records now shown: the samples
        // classed are another payload's, which the weights of this one would mismatch. The legend last given stands.
        if *classed != shown {
            return kept
                .legend
                .as_ref()
                .map(|(_, l)| l.clone())
                .unwrap_or_default();
        }
        let view = (self.placement(), counted, systems);
        if let Some((v, legend)) = &kept.legend {
            if *v == view {
                return legend.clone();
            }
        }
        let weights = legend::weights(payload.field.size, view.0, counted, view.2.as_ref());
        let legend = classified.legend(&weights);
        kept.legend = Some((view, legend.clone()));
        legend
    }

    /// Whether every sample `counted` shows has latched (`engine::frame::transport::latched`), of the picture set last,
    /// drawn yet or not; false for a picture with no records.
    ///
    /// The plan is unclear here; chose the centre copies at `E > 0`, whose outcomes are the ones the legend counts.
    pub fn latched(&self, counted: Option<legend::Counted>, stop_on_escape: bool) -> bool {
        // The payload first, then the pending one, the order [`Self::current`] locks them in.
        let shown = self.payload.lock().expect("the payload lock");
        let pending = self.pending.lock().expect("the pending lock");
        let payload = pending.as_ref().unwrap_or(&shown.1);
        let Some(stored) = &payload.stored else {
            return false;
        };
        let size = payload.field.size;
        let [columns, rows] = legend::pixels_across(size, self.placement(), counted);
        rows.iter()
            .zip(stored.records.chunks(size[0].max(1)))
            .all(|(&row, samples)| {
                row == 0
                    || columns.iter().zip(samples).all(|(&column, r)| {
                        column == 0 || engine::frame::transport::latched(r, stop_on_escape)
                    })
            })
    }

    /// What drawing the stain reported: the last draw's report, and the note on the records.
    pub fn reported(&self) -> stain::Drawn {
        stain::Drawn {
            notes: self.current().1.note.iter().cloned().collect(),
            ..self.drawn.lock().expect("the drawn lock").clone()
        }
    }

    /// Whether a draw since this was last asked was of a stain still compiling, or another stain was set. A report no draw renews does not count:
    /// the compile's end shows in a draw only, so with none a frame asked for it would be asked for for ever.
    pub fn drew_compiling(&self) -> bool {
        self.drew_compiling.swap(false, Ordering::SeqCst)
    }

    /// `f` of the view, once there is one.
    fn viewed<T>(&self, f: impl FnOnce(&mut StainView) -> T) -> Option<T> {
        let mut view = self.view.lock().expect("the view lock");
        view.as_mut()
            .and_then(|s| s.views.first_mut())
            .map(|v| f(&mut v.view))
    }

    /// How many pipelines have been compiled or tried to.
    pub fn compiles(&self) -> u64 {
        self.viewed(|v| v.compiles()).unwrap_or(0)
    }

    /// How many times the records have been uploaded.
    pub fn uploads(&self) -> u64 {
        self.viewed(|v| v.uploads()).unwrap_or(0)
    }

    /// Waits until every stain asked for has compiled: the tests'. A frame never waits for an edit's compile.
    pub fn wait(&self) {
        self.viewed(|v| v.wait());
    }

    /// A view on a target of `format` over `payload`, the `shown`th.
    fn build(
        &self,
        format: wgpu::TextureFormat,
        payload: &Payload,
        shown: u64,
    ) -> Result<View, String> {
        let RecordBytes { simstate, word, ic } = &payload.bytes;
        let view = StainView::with_copies(
            &self.context.device,
            &self.context.queue,
            format,
            payload.field.size.map(|n| n as u32),
            payload.copies,
            Records {
                simstate,
                word,
                ic,
                steps: payload.steps.as_deref(),
            },
            stain::TIER,
            payload.inputs,
        )?;
        Ok(View {
            shown,
            view,
            graph: None,
            asked: None,
            params: BTreeMap::new(),
            waiting: BTreeMap::new(),
            key: None,
            source: None,
            reads: None,
            measured: HashMap::new(),
            ranges: BTreeMap::new(),
            coloured: None,
            held: None,
            #[cfg(test)]
            hold_by_classes: false,
            chazy: false,
        })
    }

    /// Draws the field into `pass` on a target of `format`, at `placement` in its viewport.
    fn draw(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        format: wgpu::TextureFormat,
        placement: Placement,
    ) {
        let mut drawn = stain::Drawn::default();
        if let Err(why) = self.try_draw(pass, format, placement, &mut drawn) {
            drawn.problems.push(why);
        }
        self.drew_compiling
            .fetch_or(drawn.compiling, Ordering::SeqCst);
        *self.drawn.lock().expect("the drawn lock") = drawn;
    }

    /// [`RealCanvas::draw`], what the pipelines report to `report`, or why it draws nothing.
    fn try_draw(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        format: wgpu::TextureFormat,
        placement: Placement,
        report: &mut stain::Drawn,
    ) -> Result<(), String> {
        let (shown, payload) = self.current();
        let mut slot = self.view.lock().expect("the view lock");
        let graph = self.stain.lock().expect("the stain lock").clone();
        let reads = self.reads.lock().expect("the reads lock").clone();
        let stored = payload.stored.as_deref();
        #[cfg(test)]
        let broken = *self.ranges_broken.lock().expect("the broken lock");
        let show = |v: &mut View| {
            v.show(
                &graph,
                &reads,
                stored,
                #[cfg(test)]
                broken,
            )
        };
        let views = match &mut *slot {
            Some(kept) if kept.format == format => kept,
            other => other.insert(Views {
                format,
                views: Vec::new(),
                playheads: [None, None],
            }),
        };
        let size = payload.field.size.map(|n| n as u32);
        let copies = payload.copies;
        match views
            .views
            .iter()
            .position(|v| v.view.size() == size && v.view.copies() == copies)
        {
            Some(i) => {
                let mut v = views.views.remove(i);
                if v.shown != shown {
                    v.load(&payload, shown)?;
                }
                views.views.insert(0, v);
            }
            None => {
                let mut v = self.build(format, &payload, shown)?;
                // A size drawn for the first time has no last picture to keep, so it waits for its first compile.
                show(&mut v)?;
                v.view.wait();
                views.views.insert(0, v);
                views.views.truncate(KEPT_VIEWS);
            }
        }
        let v = &mut views.views[0];
        v.view
            .set_projection(&self.projection.lock().expect("the projection lock"));
        #[cfg(test)]
        if self.completion_order.load(Ordering::SeqCst) {
            v.view.wait();
        }
        // Asked for before a finished compile is taken, so one this graph supersedes is never drawn. A graph that cannot
        // be asked for leaves the last picture.
        if let Err(why) = show(v) {
            report.problems.push(why);
        }
        let previous = step_playheads(
            &mut views.playheads,
            &payload,
            v.chazy,
            #[cfg(test)]
            *self.playheads_broken.lock().expect("the broken lock"),
        );
        v.measure_chazy(&payload, &previous)?;
        v.view.cache().poll();
        v.settle();
        v.view
            .set_background(*self.background.lock().expect("the background lock"));
        v.view.set_blur(if self.stale() {
            stale_blur(size)
        } else {
            Vec::new()
        });
        // The layer is drawn in a submit of its own, before the pass this is recorded into is submitted.
        let generation = v.view.cache().generation();
        let shading = |generation| Shading {
            graph: graph.clone(),
            generation,
            background: *self.background.lock().expect("the background lock"),
            projection: *self.projection.lock().expect("the projection lock"),
        };
        #[cfg(test)]
        {
            v.hold_by_classes = self.hold_by_classes.load(Ordering::SeqCst);
        }
        v.hold(&payload, &shading(generation))?;
        let mut drawn = v.view.prepare();
        if v.view.cache().generation() != generation {
            // A compile finished between the poll and the draw, whose params are still to be set.
            v.settle();
            let now = v.view.cache().generation();
            v.hold(&payload, &shading(now))?;
            drawn = v.view.prepare();
        }
        let now = v.view.cache().generation();
        v.coloured = Some((payload.serial, shading(now)));
        let placement = view::Placement {
            centre: placement.centre,
            half: placement.half,
        };
        v.view.paint(pass, placement);
        report.key = v.key;
        report.ranges = v.ranges.clone();
        report.compiling = v.compiling();
        let errors = v.view.errors();
        report
            .problems
            .extend(errors.iter().map(ToString::to_string));
        report.errors = errors;
        report.source = v.source();
        if report.problems.is_empty() {
            drawn?;
        }
        Ok(())
    }
}

impl Canvas for RealCanvas {
    fn context(&self) -> &CanvasContext {
        &self.context
    }

    /// The plain draw: the field over the whole viewport, as the Chart builder's quick render and the Stain editor's
    /// preview draw it.
    fn draw_figure(&self, pass: &mut wgpu::RenderPass<'_>, format: wgpu::TextureFormat) {
        self.draw(pass, format, Placement::IDENTITY);
    }
}

/// The figure through the canvas trait: the placed draw, the field at [`RealCanvas::set_placement`]'s placement.
pub struct FigureCanvas(pub Arc<RealCanvas>);

impl Canvas for FigureCanvas {
    fn context(&self) -> &CanvasContext {
        self.0.context()
    }

    fn draw_figure(&self, pass: &mut wgpu::RenderPass<'_>, format: wgpu::TextureFormat) {
        self.0.draw(pass, format, self.0.placement());
    }
}
