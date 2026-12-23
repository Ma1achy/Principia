//! The fragment pipeline at runtime (TASK-M1-05; lowering contract Part 2, Part 3, Part 4, Part 5; render contract
//! Part 2; R-56, R-113), on the GPU harness's device:
//! - REQ-RENDER-003: a colour snippet supplied at runtime, in memory or as a changed `.wgsl` occupant file, compiles and
//!   swaps in without rebuilding the binary, and the sim buffers are byte-identical after it (`runtime_snippet_*`;
//!   native at M1, the wasm form re-runs at M8);
//! - REQ-RENDER-005: the same stain gives the same key and hits the cache; a failed compile keeps the previous pipeline
//!   (`fragment_cache_*`);
//! - REQ-RENDER-006: one pipeline per debug view, baked on demand, and the compositor's fixed passes
//!   (`debug_bake_*`, `compositor_*`; the review checklist holds the rest);
//! - REQ-RENDER-011: a syntax error injected into one node keeps that node's previous source and the other nodes'
//!   current ones, and the error is surfaced (`node_failure_isolation_*`);
//! - REQ-TOOL-131: rendering N frames with reporting on gives N frame records, each valid against profiler schema v1
//!   (`frame_record_*`).
//!
//! Each test registers its negative control (R-176).

use std::sync::Arc;

use ledger::gen::rust;
use render::assemble::{
    self, AssembleError, Kind, Node, Occupant, Stain, Tier, Uniform, UniformType,
};
use render::compositor::{blur_words, checked, Compositor, Direction, LAYER_FORMAT, MAX_TAPS};
use render::debug_bake::{view_keys, BakeError, DebugViews};
use render::frame_record::{blank, Applied, FrameClock, FrameRecord, RenderLoop, Stage, Stages};
use render::hot_reload::{ingest, HotReload, Snippet};
use render::pipeline_cache::{
    block_layout, encode, CompileError, FrameInputs, NodeKey, PipelineCache, PipelineKey, Requested,
};
use render::present::linear_to_srgb;
use serde_json::{json, Value};
use validation::gpu::GpuHarness;
use validation::negative_control;

/// The layers' and the target's size: 4 × 2 pixels, eight samples.
const W: u32 = 4;
const H: u32 = 2;

/// The frame's uniforms: E = 0, unit masses, fixed read params.
const INPUTS: FrameInputs = FrameInputs {
    ensemble: 0,
    ensemble_spread: 0.25,
    masses: [1.0, 1.0, 1.0],
    dt_macro: 0.01,
    delta_0: 1e-6,
    n_renorm: 16,
    horizon_steps: 1000,
    delta_sync: 0.125,
};

/// A colour occupant drawing the linear colour `rgb`.
fn flat(rgb: [f32; 3]) -> String {
    format!(
        "fn colour(ctx: Ctx) -> vec3<f32> {{ handles_validity(); return vec3<f32>({:?}, {:?}, {:?}); }}",
        rgb[0], rgb[1], rgb[2]
    )
}

/// A post occupant scaling its colour by `k`.
fn scale(k: f32) -> String {
    format!("fn recolour(ctx: Ctx, rgb: vec3<f32>) -> vec3<f32> {{ return rgb * {k:?}; }}")
}

/// A colour occupant with a syntax error in its body.
const BROKEN_COLOUR: &str =
    "fn colour(ctx: Ctx) -> vec3<f32> { handles_validity(); return vec3<f32>(0.5 0.5, 0.5); }";

/// A post occupant with a syntax error in its body.
const BROKEN_POST: &str = "fn recolour(ctx: Ctx, rgb: vec3<f32>) -> vec3<f32> { return rgb * ; }";

fn node(kind: Kind, occupant: Occupant, inputs: &[Option<usize>]) -> Node {
    Node {
        kind,
        occupant,
        inputs: inputs.to_vec(),
    }
}

/// The source of `ftle` (node 0) into the colour `colour` (1), the pass-through combiner (2), and OUT (3).
fn graph(colour: &str) -> Vec<Node> {
    vec![
        node(Kind::Source, Occupant::Field("ftle".into()), &[]),
        node(Kind::Map, Occupant::Custom(colour.into()), &[Some(0)]),
        node(
            Kind::Combiner,
            Occupant::Named("pass_through".into()),
            &[Some(1), None],
        ),
        node(Kind::Out, Occupant::None, &[Some(2)]),
    ]
}

/// [`graph`] with the post `post` (3) before OUT (4).
fn graph_post(colour: &str, post: &str) -> Vec<Node> {
    let mut g = graph(colour);
    g.pop();
    g.push(node(
        Kind::Map,
        Occupant::Custom(post.into()),
        &[Some(2), Some(0)],
    ));
    g.push(node(Kind::Out, Occupant::None, &[Some(3)]));
    g
}

fn stain(g: &[Node]) -> Stain {
    Stain::new(g.to_vec()).unwrap_or_else(|e| panic!("{e}"))
}

/// Node keys 0, 1, … for `g`.
fn keys(g: &[Node]) -> Vec<NodeKey> {
    (0..g.len() as u64).collect()
}

/// One stored `SimStateFTLE`'s size in bytes.
fn simstate_size() -> usize {
    let s = ledger::payload::structs()
        .into_iter()
        .find(|s| s.name == "SimStateFTLE")
        .expect("the FTLE stored variant");
    rust::offsets(&s).1 as usize
}

/// The rig: the harness, a render loop presenting into an `LAYER_FORMAT` target, the target, and the sim buffers,
/// filled with a byte pattern and set on the loop.
struct Rig {
    h: GpuHarness,
    rl: RenderLoop,
    target: wgpu::Texture,
    view: wgpu::TextureView,
    simstate: wgpu::Buffer,
    word: wgpu::Buffer,
}

fn rig() -> Rig {
    use wgpu::util::DeviceExt;
    let h = GpuHarness::new().expect("a GPU device");
    let mut rl = RenderLoop::new(h.device(), h.queue(), LAYER_FORMAT, W, H)
        .unwrap_or_else(|e| panic!("{e}"));
    let target = h.device().create_texture(&wgpu::TextureDescriptor {
        label: Some("target"),
        size: wgpu::Extent3d {
            width: W,
            height: H,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: LAYER_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let samples = (W * H) as usize;
    let pattern = |n: usize, salt: u8| -> Vec<u8> {
        (0..n)
            .map(|i| (i as u8).wrapping_mul(31).wrapping_add(salt))
            .collect()
    };
    let buffer = |label: &str, contents: &[u8]| {
        h.device()
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents,
                usage: wgpu::BufferUsages::STORAGE
                    | wgpu::BufferUsages::COPY_SRC
                    | wgpu::BufferUsages::COPY_DST,
            })
    };
    let simstate = buffer("simstate", &pattern(samples * simstate_size(), 7));
    let word = buffer("word", &pattern(samples * 16, 3));
    rl.set_sim(simstate.clone(), Some(word.clone()));
    Rig {
        h,
        rl,
        target,
        view,
        simstate,
        word,
    }
}

impl Rig {
    /// Renders one frame and reads the target back.
    fn frame(&mut self) -> Vec<[u8; 4]> {
        self.rl.frame(&INPUTS, &self.view);
        read_texture(&self.h, &self.target)
    }

    /// Requests `g` at the full tier, keyed 0, 1, …, and waits for the worker.
    fn request(&mut self, g: &[Node]) -> Requested {
        let r = self
            .rl
            .cache()
            .request(&stain(g), &keys(g), Tier::FULL)
            .unwrap_or_else(|e| panic!("{e}"));
        self.rl.cache().wait();
        r
    }

    /// The sim buffers' bytes, read back.
    fn sim_bytes(&self) -> (Vec<u8>, Vec<u8>) {
        (
            read_buffer(&self.h, &self.simstate),
            read_buffer(&self.h, &self.word),
        )
    }
}

/// `buffer`'s bytes, copied to a mappable buffer and read.
fn read_buffer(h: &GpuHarness, buffer: &wgpu::Buffer) -> Vec<u8> {
    let staging = h.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback"),
        size: buffer.size(),
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = h.device().create_command_encoder(&Default::default());
    encoder.copy_buffer_to_buffer(buffer, 0, &staging, 0, buffer.size());
    h.queue().submit([encoder.finish()]);
    map(h, &staging)
}

fn map(h: &GpuHarness, staging: &wgpu::Buffer) -> Vec<u8> {
    let slice = staging.slice(..);
    slice.map_async(wgpu::MapMode::Read, |r| r.expect("map"));
    h.device()
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("poll");
    let out = slice.get_mapped_range().expect("range").to_vec();
    staging.unmap();
    out
}

/// A `W` × `H` 8-bit RGBA texture's pixels, row by row.
fn read_texture(h: &GpuHarness, texture: &wgpu::Texture) -> Vec<[u8; 4]> {
    let row = 256u32;
    let staging = h.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("texture readback"),
        size: u64::from(row * H),
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = h.device().create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &staging,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: Some(H),
            },
        },
        wgpu::Extent3d {
            width: W,
            height: H,
            depth_or_array_layers: 1,
        },
    );
    h.queue().submit([encoder.finish()]);
    let bytes = map(h, &staging);
    let mut out = Vec::new();
    for y in 0..H as usize {
        for x in 0..W as usize {
            let at = y * row as usize + x * 4;
            out.push([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
        }
    }
    out
}

/// A fresh path in a scratch folder of its own, named for `stem`, so tests run in parallel never
/// share a file.
fn scratch(stem: &str) -> std::path::PathBuf {
    let dir = validation::scratch_path!(format!("pipeline_runtime_{stem}"));
    std::fs::create_dir_all(&dir).expect("scratch");
    dir.join(format!("{stem}.wgsl"))
}

/// The 8-bit sRGB encoding of linear `v`.
fn srgb8(v: f64) -> u8 {
    (linear_to_srgb(v) * 255.0).round() as u8
}

/// Every pixel is the linear colour `rgb`, opaque, within one 8-bit step.
fn assert_all(pixels: &[[u8; 4]], rgb: [f64; 3], what: &str) {
    let want = [srgb8(rgb[0]), srgb8(rgb[1]), srgb8(rgb[2]), 255];
    for (i, p) in pixels.iter().enumerate() {
        let close = p.iter().zip(&want).all(|(&g, &w)| g.abs_diff(w) <= 1);
        assert!(
            close,
            "{what}: pixel {i} is {p:?}, not {want:?} (linear {rgb:?})"
        );
    }
}

// ── REQ-RENDER-003: a runtime snippet ────────────────────────────────────────────────────────────────────────────

/// What a control breaks in [`check_runtime_snippet`].
#[derive(Clone, Copy, PartialEq)]
enum Fault {
    None,
    /// The sim buffer is written between the two renders.
    WriteSim,
}

/// Renders a colour supplied in memory, then one supplied as an occupant file the program polls, each compiled and
/// swapped in at runtime; checks the pixels and that the sim buffers did not change.
fn check_runtime_snippet(fault: Fault) {
    let mut r = rig();
    let before = r.sim_bytes();
    let mut g = graph(&flat([0.0, 0.0, 0.0]));
    let first = Snippet::Source(flat([0.25, 0.5, 0.75]))
        .text()
        .expect("in memory");
    let s = ingest(&mut g, 1, &first).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        g[1].occupant,
        Occupant::Custom(first.clone()),
        "ingest leaves the node"
    );
    assert_eq!(
        r.rl.cache().request(&s, &keys(&g), Tier::FULL),
        Ok(Requested::Queued)
    );
    r.rl.cache().wait();
    assert_all(&r.frame(), [0.25, 0.5, 0.75], "the in-memory snippet");
    let compiles = r.rl.cache().compiles();

    let file = scratch("colour");
    let second = flat([0.75, 0.125, 0.5]);
    std::fs::write(&file, &second).expect("write the occupant file");
    assert_eq!(Snippet::File(file.clone()).text().expect("read"), second);
    let mut reload = HotReload::new();
    reload.watch(1, &file);
    if fault == Fault::WriteSim {
        r.h.queue().write_buffer(&r.simstate, 0, &[0xff; 4]);
    }
    for (n, text) in reload.poll() {
        let s = ingest(&mut g, n, &text).unwrap_or_else(|e| panic!("{e}"));
        r.rl.cache()
            .request(&s, &keys(&g), Tier::FULL)
            .unwrap_or_else(|e| panic!("{e}"));
    }
    r.rl.cache().wait();
    assert_all(
        &r.frame(),
        [0.75, 0.125, 0.5],
        "the snippet read from its file",
    );
    assert_eq!(
        r.rl.cache().compiles(),
        compiles + 1,
        "the file's snippet compiled once"
    );
    assert!(
        r.rl.cache().errors().is_empty(),
        "{:?}",
        r.rl.cache().errors()
    );
    let after = r.sim_bytes();
    assert!(before.0 == after.0, "the SimState buffer changed");
    assert!(before.1 == after.1, "the word buffer changed");
    let _ = std::fs::remove_file(&file);
}

#[test]
fn runtime_snippet_compiles_and_swaps_in_leaving_sim_buffers_identical() {
    check_runtime_snippet(Fault::None);
}

negative_control!(
    runtime_snippet_compiles_and_swaps_in_leaving_sim_buffers_identical,
    "a write to the sim buffer between the renders shows as a changed buffer",
    expected = "the SimState buffer changed",
    check_runtime_snippet(Fault::WriteSim)
);

/// The file poll reports a watched file's text once, a change again, and nothing for an unchanged or unwatched
/// file.
fn check_file_poll(rewrite: bool) {
    let (a, b, missing) = (scratch("poll_a"), scratch("poll_b"), scratch("missing"));
    std::fs::write(&a, "one").expect("write");
    std::fs::write(&b, "two").expect("write");
    let mut reload = HotReload::new();
    reload.watch(3, &a);
    reload.watch(1, &b);
    reload.watch(5, &missing);
    assert_eq!(
        reload.poll(),
        vec![(1, "two".to_owned()), (3, "one".to_owned())],
        "the first poll reports each readable file, by node"
    );
    assert_eq!(
        reload.poll(),
        Vec::new(),
        "an unchanged file is not reported"
    );
    if rewrite {
        std::fs::write(&a, "three!").expect("rewrite");
    }
    assert_eq!(
        reload.poll(),
        vec![(3, "three!".to_owned())],
        "a rewritten file is reported"
    );
    std::fs::write(&missing, "late").expect("write");
    reload.unwatch(3);
    std::fs::write(&a, "four, longer").expect("rewrite");
    assert_eq!(
        reload.poll(),
        vec![(5, "late".to_owned())],
        "a file that appears is reported; an unwatched one is not"
    );
    for f in [a, b, missing] {
        let _ = std::fs::remove_file(f);
    }
}

#[test]
fn runtime_snippet_file_poll_reports_changes() {
    check_file_poll(true);
}

negative_control!(
    runtime_snippet_file_poll_reports_changes,
    "a file not rewritten is not reported as changed",
    expected = "a rewritten file is reported",
    check_file_poll(false)
);

/// `ingest` refuses a node the stain lacks and a malformed declaration, the nodes unchanged.
fn check_ingest_refusals(node: usize) {
    let mut g = graph(&flat([0.5, 0.5, 0.5]));
    let before = g.clone();
    let err = ingest(&mut g, node, &flat([0.1, 0.2, 0.3])).expect_err("no such node");
    assert!(
        matches!(&err, AssembleError::Occupant(m) if m.contains("no node 9")),
        "{err}"
    );
    assert_eq!(g, before, "a refused ingest changed the nodes");
    let malformed = format!("// @uniform gain: f64 = 1\n{}", flat([0.1, 0.2, 0.3]));
    let err = ingest(&mut g, 1, &malformed).expect_err("a malformed declaration");
    assert!(matches!(err, AssembleError::Declaration { .. }), "{err:?}");
    assert_eq!(g, before, "a refused ingest changed the nodes");
}

#[test]
fn runtime_snippet_ingest_refusals_leave_the_nodes() {
    check_ingest_refusals(9);
}

negative_control!(
    runtime_snippet_ingest_refusals_leave_the_nodes,
    "ingesting into a node the stain has is not refused",
    expected = "no such node",
    check_ingest_refusals(1)
);

// ── REQ-RENDER-005: the fragment cache ──────────────────────────────────────────────────────────────────────────

/// `g`'s nodes reordered: OUT, the combiner, the colour, the source, wired to match; one graph, another construction.
fn reordered(colour: &str) -> Vec<Node> {
    vec![
        node(Kind::Source, Occupant::Field("ftle".into()), &[]),
        node(Kind::Map, Occupant::Custom(colour.into()), &[Some(0)]),
        node(Kind::Map, Occupant::None, &[None]),
        node(
            Kind::Combiner,
            Occupant::Named("pass_through".into()),
            &[Some(1), None],
        ),
        node(Kind::Out, Occupant::None, &[Some(3)]),
    ]
}

/// The same stain twice, built two ways: one key, one compile, the second request a hit on the same pipeline; another
/// tier is another key, and the ensemble's copy count, a uniform, is in none (R-145).
fn check_cache_hit(second: &[Node]) {
    let mut r = rig();
    let colour = flat([0.5, 0.25, 0.125]);
    let first = graph(&colour);
    let k1 = PipelineKey::new(&stain(&first), Tier::FULL);
    let k2 = PipelineKey::new(&stain(second), Tier::FULL);
    assert_eq!(k1.fragment, stain(&first).canonical().fragment_key());
    assert_eq!(k2, k1, "the same stain built two ways gives two keys");
    assert_eq!((k1.has_ftle, k1.has_word), (true, true));
    assert_eq!(k1.tier(), Tier::FULL);
    assert_eq!(r.request(&first), Requested::Queued);
    assert_eq!(r.rl.cache().compiles(), 1);
    let compiled = Arc::clone(r.rl.cache().current().expect("compiled"));
    assert_eq!(compiled.key(), k1);
    let got =
        r.rl.cache()
            .request(&stain(second), &keys(second), Tier::FULL)
            .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(got, Requested::Hit, "not a cache hit");
    assert_eq!(
        r.rl.cache().last_valid(4),
        Some(Occupant::None),
        "a hit did not record its nodes' occupants as valid"
    );
    assert_eq!(r.rl.cache().compiles(), 1, "a hit compiled");
    assert!(Arc::ptr_eq(
        r.rl.cache().current().expect("current"),
        &compiled
    ));
    assert!(r.rl.cache().get(k1).is_some());
    let no_ftle = Tier {
        has_ftle: false,
        has_word: true,
    };
    let no_word = Tier {
        has_ftle: true,
        has_word: false,
    };
    for tier in [no_ftle, no_word] {
        let k = PipelineKey::new(&stain(&first), tier);
        assert_ne!(k, k1, "{tier:?} shares the full tier's key");
        assert_eq!(k.fragment, k1.fragment, "the tier is in the fragment key");
        assert!(r.rl.cache().get(k).is_none());
    }
    assert_all(&r.frame(), [0.5, 0.25, 0.125], "E = 0");
    let mut e1 = INPUTS;
    e1.ensemble = 3;
    r.rl.frame(&e1, &r.view);
    assert_all(&read_texture(&r.h, &r.target), [0.5, 0.25, 0.125], "E = 3");
    assert_eq!(r.rl.cache().compiles(), 1, "a change of E recompiled");
}

#[test]
fn fragment_cache_same_stain_same_key_hits() {
    check_cache_hit(&reordered(&flat([0.5, 0.25, 0.125])));
}

negative_control!(
    fragment_cache_same_stain_same_key_hits,
    "a different stain is not the same key",
    expected = "gives two keys",
    check_cache_hit(&reordered(&flat([0.5, 0.25, 0.25])))
);

/// [`reordered`] with the shipped pass-through combiner's file pasted in as a custom: the same code, so the same key,
/// and the request is a hit on the pipeline the shipped one compiled.
fn pasted_pass_through(colour: &str) -> Vec<Node> {
    let mut g = reordered(colour);
    let text = render::registry::named(Kind::Combiner, "pass_through")
        .unwrap_or_else(|e| panic!("{e}"))
        .source
        .clone();
    assert_eq!(g[3].kind, Kind::Combiner);
    g[3].occupant = Occupant::Custom(text);
    g
}

#[test]
fn fragment_cache_shipped_and_pasted_compile_once() {
    check_cache_hit(&pasted_pass_through(&flat([0.5, 0.25, 0.125])));
}

negative_control!(
    fragment_cache_shipped_and_pasted_compile_once,
    "a pasted copy whose key differs from the shipped source's, as one that wrote the shipped id into it would",
    expected = "gives two keys",
    {
        let mut pasted = pasted_pass_through(&flat([0.5, 0.25, 0.125]));
        let Occupant::Custom(text) = &mut pasted[3].occupant else {
            panic!("the pasted source");
        };
        text.push_str("\nconst SHIPPED_AS: u32 = 1u;\n");
        check_cache_hit(&pasted)
    }
);

/// A failed compile keeps the previous pipeline: a stain whose new node fails with no last valid source surfaces a
/// stain error and changes nothing; one whose changed node fails falls back to that node's last valid occupant, here
/// the whole previous stain, compiled once.
fn check_failure_keeps(broken: &str) {
    let mut r = rig();
    let good = graph(&flat([0.25, 0.25, 0.75]));
    r.request(&good);
    let previous = Arc::clone(r.rl.cache().current().expect("compiled"));
    assert_eq!(r.rl.cache().compiles(), 1);

    // New keys: no node has a last valid source, so none can fall back.
    let bad = graph(broken);
    let fresh_keys: Vec<NodeKey> = (100..104).collect();
    r.rl.cache()
        .request(&stain(&bad), &fresh_keys, Tier::FULL)
        .unwrap_or_else(|e| panic!("{e}"));
    r.rl.cache().wait();
    assert!(
        Arc::ptr_eq(r.rl.cache().current().expect("current"), &previous),
        "a failed compile replaced the previous pipeline"
    );
    let errors = r.rl.cache().errors().to_vec();
    assert!(
        matches!(&errors[..], [CompileError::Stain(why)] if why.contains("n1_colour")),
        "{errors:?}"
    );
    assert_eq!(r.rl.cache().last_valid(101), None);
    assert_eq!(r.rl.cache().compiles(), 1);
    assert_all(&r.frame(), [0.25, 0.25, 0.75], "after the failure");

    // The same keys: node 1 falls back to its last valid occupant, the previous stain.
    r.request(&bad);
    assert!(Arc::ptr_eq(
        r.rl.cache().current().expect("current"),
        &previous
    ));
    assert!(
        matches!(
            r.rl.cache().errors(),
            [CompileError::Node {
                node: 1,
                key: 1,
                ..
            }]
        ),
        "{:?}",
        r.rl.cache().errors()
    );
    assert_eq!(r.rl.cache().compiles(), 1, "the fallback compiled again");
    assert_eq!(
        r.rl.cache().last_valid(1),
        Some(Occupant::Custom(flat([0.25, 0.25, 0.75])))
    );
    let shown = r.rl.cache().errors()[0].to_string();
    assert!(shown.contains("keeps its last valid source"), "{shown}");
    assert_all(&r.frame(), [0.25, 0.25, 0.75], "after the fallback");
    assert_eq!(r.request(&good), Requested::Hit);
    assert!(r.rl.cache().errors().is_empty(), "a hit kept the errors");
}

#[test]
fn fragment_cache_failed_compile_keeps_previous_pipeline() {
    check_failure_keeps(BROKEN_COLOUR);
}

negative_control!(
    fragment_cache_failed_compile_keeps_previous_pipeline,
    "a colour that compiles replaces the previous pipeline",
    expected = "a failed compile replaced the previous pipeline",
    check_failure_keeps(&flat([0.5, 0.5, 0.5]))
);

/// A request equal to the one with the worker is pending; of two requests, only the later swaps in; a prepared stain
/// compiles into the cache without becoming current, and a request for it then hits. Whether the earlier request
/// compiled depends on whether the worker took it before the later one superseded it, so nothing here counts on it:
/// the compile count is checked only across the prepare (review 5410432126 C6).
fn check_requests(later: &str) {
    let mut r = rig();
    let a = graph(&flat([0.125, 0.25, 0.5]));
    let b = graph(later);
    let cache = r.rl.cache();
    assert_eq!(
        cache.request(&stain(&a), &keys(&a), Tier::FULL),
        Ok(Requested::Queued)
    );
    assert_eq!(
        cache.request(&stain(&a), &keys(&a), Tier::FULL),
        Ok(Requested::Pending)
    );
    assert_eq!(
        cache.request(&stain(&b), &keys(&b), Tier::FULL),
        Ok(Requested::Queued)
    );
    assert_eq!(cache.in_flight(), 2);
    assert!(cache.wait(), "the later request did not swap in");
    assert_eq!(cache.in_flight(), 0);
    let kb = PipelineKey::new(&stain(&b), Tier::FULL);
    assert_eq!(
        cache.current().expect("current").key(),
        kb,
        "the earlier request swapped in last"
    );
    let compiles = cache.compiles();
    let c = graph(&flat([0.875, 0.5, 0.125]));
    cache
        .prepare(&stain(&c), &keys(&c), Tier::FULL)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(!cache.wait(), "a prepared stain swapped in");
    assert_eq!(cache.current().expect("current").key(), kb);
    assert_eq!(cache.compiles(), compiles + 1, "the prepare compiled once");
    cache
        .prepare(&stain(&c), &keys(&c), Tier::FULL)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(cache.in_flight(), 0, "a compiled stain was prepared again");
    assert_eq!(
        cache.request(&stain(&c), &keys(&c), Tier::FULL),
        Ok(Requested::Hit)
    );
    assert!(!cache.poll());
    // A hit after a queued request: the queued one, when it finishes, does not swap in over the hit.
    let d = graph(&flat([0.0625, 0.0625, 0.0625]));
    assert_eq!(
        cache.request(&stain(&d), &keys(&d), Tier::FULL),
        Ok(Requested::Queued)
    );
    assert_eq!(
        cache.request(&stain(&c), &keys(&c), Tier::FULL),
        Ok(Requested::Hit)
    );
    assert!(!cache.wait(), "a superseded request swapped in");
    assert_all(&r.frame(), [0.875, 0.5, 0.125], "the prepared stain");
}

#[test]
fn fragment_cache_latest_request_wins() {
    check_requests(&flat([0.5, 0.125, 0.25]));
}

negative_control!(
    fragment_cache_latest_request_wins,
    "two requests of one stain: the second is pending, not queued",
    expected = "left: Ok(Pending)",
    check_requests(&flat([0.125, 0.25, 0.5]))
);

/// A request's keys are one per node, distinct.
fn check_keys_refused(n: usize) {
    let h = GpuHarness::new().expect("a GPU device");
    let mut cache = PipelineCache::new(h.device());
    let g = graph(&flat([0.5, 0.5, 0.5]));
    let s = stain(&g);
    let short: Vec<NodeKey> = (0..n as u64).collect();
    let err = cache
        .request(&s, &short, Tier::FULL)
        .expect_err("too few keys");
    assert_eq!(err.to_string(), format!("{n} node keys for 4 nodes"));
    let err = cache
        .request(&s, &[0, 1, 1, 2], Tier::FULL)
        .expect_err("a repeated key");
    assert_eq!(err.to_string(), "two nodes share a key");
    assert!(cache.prepare(&s, &[0, 1, 1, 2], Tier::FULL).is_err());
    assert_eq!(cache.in_flight(), 0);
}

#[test]
fn fragment_cache_refuses_bad_keys() {
    check_keys_refused(3);
}

negative_control!(
    fragment_cache_refuses_bad_keys,
    "four keys for four nodes are not refused",
    expected = "too few keys",
    check_keys_refused(4)
);

/// The uniform layout: each member at the next multiple of its alignment, the block a multiple of 16; and the
/// encoding of each type.
fn check_layout(vec3_align: u64) {
    let u = |name: &str, ty: UniformType| Uniform {
        name: name.into(),
        ty,
        default: vec![0.0; ty.components()],
        range: None,
        any_kind: false,
        scalars: false,
        baked: false,
    };
    let schema = [
        u("a", UniformType::F32),
        u("b", UniformType::Vec3),
        u("c", UniformType::F32),
        u("d", UniformType::Vec2),
        u("e", UniformType::Vec4),
        u("f", UniformType::U32),
        u("g", UniformType::I32),
    ];
    let (offsets, size) = block_layout(&schema);
    assert_eq!(offsets, vec![0, vec3_align, 28, 32, 48, 64, 68]);
    assert_eq!(size, 80);
    assert_eq!(block_layout(&[]), (vec![], 0));
    assert_eq!(block_layout(&schema[..1]).1, 16);
    assert_eq!(encode(UniformType::I32, &[-2.0]), (-2i32).to_le_bytes());
    assert_eq!(encode(UniformType::U32, &[7.0]), 7u32.to_le_bytes());
    assert_eq!(encode(UniformType::F32, &[0.5]), 0.5f32.to_le_bytes());
    assert_eq!(
        encode(UniformType::Vec2, &[1.5, -3.0]),
        [1.5f32.to_le_bytes(), (-3.0f32).to_le_bytes()].concat()
    );
}

#[test]
fn fragment_cache_uniform_layout() {
    check_layout(16);
}

negative_control!(
    fragment_cache_uniform_layout,
    "a vec3 packed at 4 bytes is not WGSL's uniform layout",
    expected = "assertion `left == right` failed",
    check_layout(4)
);

/// The frame block's words in declaration order, the read params padded to their 32 bytes, and the prelude's from E.
fn check_frame_words(width: u32) {
    let w = INPUTS.words(width);
    assert_eq!(
        w,
        [
            1.0f32.to_bits(),
            1.0f32.to_bits(),
            1.0f32.to_bits(),
            0.25f32.to_bits(),
            0.01f32.to_bits(),
            1e-6f32.to_bits(),
            16,
            1000,
            0.125f32.to_bits(),
            0,
            0,
            0,
            4,
            0,
            0,
            0
        ]
    );
    // The prelude's words: E's flag, then the canvas background, linear, by default the recorded one (REQ-COL-108).
    let bg = render::present::canvas_background().map(f32::to_bits);
    assert_eq!(INPUTS.prelude_words(), [0, bg[0], bg[1], bg[2]]);
    let mut e = INPUTS;
    e.ensemble = 2;
    assert_eq!(e.prelude_words(), [1, bg[0], bg[1], bg[2]]);
    assert_eq!(
        e.prelude_words_on([0.5, 0.25, 0.125]),
        [1, 0.5f32.to_bits(), 0.25f32.to_bits(), 0.125f32.to_bits()],
        "the background a caller gives"
    );
}

#[test]
fn fragment_cache_frame_words() {
    check_frame_words(4);
}

negative_control!(
    fragment_cache_frame_words,
    "another width is another block",
    expected = "assertion `left == right` failed",
    check_frame_words(5)
);

/// The canvas background is the prelude's uniform (R-467 D2; REQ-COL-108): a colour drawing `canvas_background()`
/// draws the default, `render::present::canvas_background`, and, once the loop's caller sets another, that one, with no
/// compile. With `set` off, the background is left at the default.
fn check_background(set: bool) {
    let mut r = rig();
    let g = graph(
        "fn colour(ctx: Ctx) -> vec3<f32> { handles_validity(); return canvas_background(); }",
    );
    r.request(&g);
    let default = render::present::canvas_background().map(f64::from);
    assert_all(&r.frame(), default, "the default background");
    let compiles = r.rl.cache().compiles();
    if set {
        r.rl.set_background([0.75, 0.5, 0.25]);
    }
    assert_all(&r.frame(), [0.75, 0.5, 0.25], "the caller's background");
    assert_eq!(
        r.rl.cache().compiles(),
        compiles,
        "a background is no compile"
    );
}

#[test]
fn fragment_cache_background_uniform() {
    check_background(true);
}

negative_control!(
    fragment_cache_background_uniform,
    "a loop whose background is never set draws the default",
    expected = "the caller's background",
    check_background(false)
);

/// A node's param is a uniform: an edit redraws without a compile, and the key does not move (lowering Part 3, Part 5).
fn check_params(edit: bool) {
    let mut r = rig();
    let colour = "// @uniform gain: f32 = 0.5 [0, 1]\n\
                  // @uniform tint: vec3<f32> = (1, 0.5, 0.25)\n\
                  fn colour(ctx: Ctx) -> vec3<f32> { handles_validity(); return uniforms.tint * uniforms.gain; }";
    let g = graph(colour);
    r.request(&g);
    assert_all(&r.frame(), [0.5, 0.25, 0.125], "the defaults");
    let compiled = Arc::clone(r.rl.cache().current().expect("compiled"));
    let key = compiled.key();
    let blocks = compiled.blocks();
    assert_eq!(blocks.len(), 1);
    let names: Vec<&str> = blocks[0].uniforms.iter().map(|u| u.name.as_str()).collect();
    assert_eq!(
        (
            blocks[0].position,
            r.rl.cache().live_keys()[blocks[0].position],
            blocks[0].binding,
            names,
            blocks[0].offsets.clone()
        ),
        (1, 1, 1, vec!["gain", "tint"], vec![0, 16])
    );
    if edit {
        assert_eq!(
            r.rl.set_param(1, "gain", &[0.25])
                .unwrap_or_else(|e| panic!("{e}")),
            Applied::Now
        );
    }
    assert_all(&r.frame(), [0.25, 0.125, 0.0625], "after the edit");
    assert_eq!(r.rl.cache().compiles(), 1, "a param edit compiled");
    assert_eq!(r.rl.binds(), 1, "a param edit rebound");
    assert_eq!(r.rl.cache().current().expect("current").key(), key);
    assert!(r.rl.set_param(1, "gain", &[2.0]).is_err(), "out of range");
    assert!(
        r.rl.set_param(1, "none", &[0.5]).is_err(),
        "no such uniform"
    );
    assert!(
        r.rl.set_param(0, "gain", &[0.5]).is_err(),
        "the source declares no gain"
    );
    // A param set before its stain compiles is written when it does.
    let g2 = graph(&colour.replace("gain;", "gain * 2.0;"));
    let k2: Vec<NodeKey> = vec![10, 11, 12, 13];
    assert_eq!(
        r.rl.set_param(11, "tint", &[0.5, 0.5, 0.5])
            .unwrap_or_else(|e| panic!("{e}")),
        Applied::Later,
        "a node not yet live took its param now"
    );
    r.rl.cache()
        .request(&stain(&g2), &k2, Tier::FULL)
        .unwrap_or_else(|e| panic!("{e}"));
    r.rl.cache().wait();
    assert_all(
        &r.frame(),
        [0.5, 0.5, 0.5],
        "a param set before its compile",
    );
}

#[test]
fn fragment_cache_params_are_uniforms() {
    check_params(true);
}

negative_control!(
    fragment_cache_params_are_uniforms,
    "without the edit, the default draws",
    expected = "after the edit",
    check_params(false)
);

/// A colour with the uniforms `gain` (default 0.5) and `tint` (default (1, 0.5, 0.25)), drawing `tint · gain`.
const GAIN_COLOUR: &str = "// @uniform gain: f32 = 0.5 [0, 1]\n\
                           // @uniform tint: vec3<f32> = (1, 0.5, 0.25)\n\
                           fn colour(ctx: Ctx) -> vec3<f32> { handles_validity(); return uniforms.tint * uniforms.gain; }";

/// A cache hit for the same stain built another way, its nodes under other keys (a node deleted and added again, the
/// graph built in another order): the hit draws its own nodes' params, the defaults, and a param edit on it reaches
/// the GPU at its node's canonical position; the first stain, requested again, gets its own params back. Each param
/// edit compiles nothing (lowering Part 5; render contract Part 2).
fn check_hit_params(edit: bool) {
    let mut r = rig();
    let first = graph(GAIN_COLOUR);
    r.request(&first);
    assert_eq!(
        r.rl.set_param(1, "gain", &[0.25])
            .unwrap_or_else(|e| panic!("{e}")),
        Applied::Now
    );
    assert_all(&r.frame(), [0.25, 0.125, 0.0625], "the first stain's edit");
    let compiled = Arc::clone(r.rl.cache().current().expect("compiled"));

    // An unwired brightness first: every node at another index, under another key.
    let mut second = vec![node(Kind::Map, Occupant::None, &[None])];
    second.extend(graph(GAIN_COLOUR).into_iter().map(|mut n| {
        n.inputs = n.inputs.iter().map(|i| i.map(|j| j + 1)).collect();
        n
    }));
    let second_keys: Vec<NodeKey> = vec![30, 31, 32, 33, 34];
    let got =
        r.rl.cache()
            .request(&stain(&second), &second_keys, Tier::FULL)
            .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        got,
        Requested::Hit,
        "the same stain built another way did not hit"
    );
    assert!(Arc::ptr_eq(
        r.rl.cache().current().expect("current"),
        &compiled
    ));
    assert_eq!(r.rl.cache().live_keys(), &[31, 32, 33, 34]);
    assert_all(&r.frame(), [0.5, 0.25, 0.125], "the hit's own defaults");
    if edit {
        assert_eq!(
            r.rl.set_param(32, "gain", &[0.75])
                .unwrap_or_else(|e| panic!("{e}")),
            Applied::Now,
            "a live node's edit after a hit was not written"
        );
    }
    assert_all(&r.frame(), [0.75, 0.375, 0.1875], "the edit after the hit");
    assert_eq!(
        r.rl.set_param(1, "gain", &[1.0])
            .unwrap_or_else(|e| panic!("{e}")),
        Applied::Later,
        "a node not live in the current stain took its param now"
    );
    assert_all(
        &r.frame(),
        [0.75, 0.375, 0.1875],
        "an edit to a node not live",
    );

    assert_eq!(r.request(&first), Requested::Hit);
    assert_all(
        &r.frame(),
        [1.0, 0.5, 0.25],
        "the first stain's params back",
    );
    assert_eq!(r.rl.cache().compiles(), 1, "a param edit or a hit compiled");
}

#[test]
fn fragment_cache_hit_with_other_node_keys_takes_param_edits() {
    check_hit_params(true);
}

negative_control!(
    fragment_cache_hit_with_other_node_keys_takes_param_edits,
    "without the edit, the hit draws its defaults",
    expected = "the edit after the hit",
    check_hit_params(false)
);

/// How [`check_shared_blocks`] makes the first stain current again after the edit on the second.
#[derive(Clone, Copy, PartialEq)]
enum Back {
    /// A request for it, a cache hit.
    Hit,
    /// A request under its node keys whose colour fails to assemble: the worker falls back to its last valid source,
    /// the first stain's, and the swap brings back the same pipeline and the same node keys.
    Fallback,
}

/// Two stains of one pipeline share its node blocks: a param edit made on the second while the first is the one bound
/// never reaches the first. The first compiles and a frame draws it; the second, the same graph under other node keys,
/// is requested, a hit, and no frame draws it; a param edit on one of its nodes is written to the shared block at
/// once; the first is made current again, by `back` (`None`, the control: the second stays current); the next frame draws the first with its own params, the defaults.
/// The pipeline's groups are made once (review 5410181424 C5).
fn check_shared_blocks(back: Option<Back>) {
    let mut r = rig();
    let first = graph(GAIN_COLOUR);
    r.request(&first);
    assert_all(&r.frame(), [0.5, 0.25, 0.125], "the first stain's defaults");
    let second_keys: Vec<NodeKey> = vec![30, 31, 32, 33];
    assert_eq!(
        r.rl.cache()
            .request(&stain(&first), &second_keys, Tier::FULL)
            .unwrap_or_else(|e| panic!("{e}")),
        Requested::Hit
    );
    assert_eq!(
        r.rl.set_param(31, "gain", &[1.0])
            .unwrap_or_else(|e| panic!("{e}")),
        Applied::Now
    );
    match back {
        None => {}
        Some(Back::Hit) => assert_eq!(r.request(&first), Requested::Hit),
        Some(Back::Fallback) => {
            assert_eq!(r.request(&graph(BROKEN_COLOUR)), Requested::Queued);
            assert!(
                matches!(r.rl.cache().errors(), [CompileError::Node { key: 1, .. }]),
                "{:?}",
                r.rl.cache().errors()
            );
            assert_eq!(r.rl.cache().live_keys(), &[0, 1, 2, 3]);
        }
    }
    assert_all(
        &r.frame(),
        [0.5, 0.25, 0.125],
        "the first stain drew with the second's param",
    );
    assert_eq!(r.rl.cache().compiles(), 1, "a hit or a fallback compiled");
    assert_eq!(r.rl.binds(), 1, "a stain of the bound pipeline rebound");
}

#[test]
fn fragment_cache_param_edit_on_a_stain_sharing_the_pipeline_stays_its_own() {
    check_shared_blocks(Some(Back::Hit));
}

negative_control!(
    fragment_cache_param_edit_on_a_stain_sharing_the_pipeline_stays_its_own,
    "with the second stain still current, its edit draws",
    expected = "the first stain drew with the second's param",
    check_shared_blocks(None)
);

#[test]
fn fragment_cache_param_edit_on_a_stain_sharing_the_pipeline_stays_its_own_after_a_fallback() {
    check_shared_blocks(Some(Back::Fallback));
}

negative_control!(
    fragment_cache_param_edit_on_a_stain_sharing_the_pipeline_stays_its_own_after_a_fallback,
    "with the second stain still current, its edit draws",
    expected = "the first stain drew with the second's param",
    check_shared_blocks(None)
);

/// A host requesting the current stain again every frame, under its node keys (`rekey` false), leaves the current
/// request as it is: the generation the loop binds against does not change, and each frame draws the param edit made
/// before, with the groups made once. `rekey`, the control, requests it under other node keys, another request.
fn check_rerequest(rekey: bool) {
    let mut r = rig();
    let g = graph(GAIN_COLOUR);
    r.request(&g);
    assert_eq!(
        r.rl.set_param(1, "gain", &[0.25])
            .unwrap_or_else(|e| panic!("{e}")),
        Applied::Now
    );
    assert_all(&r.frame(), [0.25, 0.125, 0.0625], "the edit");
    let generation = r.rl.cache().generation();
    let k: Vec<NodeKey> = if rekey {
        vec![40, 41, 42, 43]
    } else {
        keys(&g)
    };
    for _ in 0..3 {
        assert_eq!(
            r.rl.cache()
                .request(&stain(&g), &k, Tier::FULL)
                .unwrap_or_else(|e| panic!("{e}")),
            Requested::Hit
        );
        assert_eq!(
            r.rl.cache().generation(),
            generation,
            "a request for the current stain changed the current request"
        );
        assert_all(&r.frame(), [0.25, 0.125, 0.0625], "the edit, re-requested");
    }
    assert_eq!(r.rl.binds(), 1, "a re-request rebound");
}

#[test]
fn fragment_cache_rerequest_of_the_current_stain_changes_nothing() {
    check_rerequest(false);
}

negative_control!(
    fragment_cache_rerequest_of_the_current_stain_changes_nothing,
    "under other node keys, the request is another",
    expected = "a request for the current stain changed the current request",
    check_rerequest(true)
);

// ── REQ-RENDER-011: per-node failure isolation ──────────────────────────────────────────────────────────────────

/// A colour and a post compiled, then both edited, `broken` (1 or 3) given a syntax error: the broken node keeps its
/// previous source, the other takes its current one, and the error names the broken node. Fixing it compiles whole.
fn check_isolation(broken: usize) {
    let mut r = rig();
    let g0 = graph_post(&flat([0.25, 0.5, 0.75]), &scale(0.5));
    r.request(&g0);
    assert_all(&r.frame(), [0.125, 0.25, 0.375], "the first stain");
    let new_colour = flat([0.75, 0.5, 0.25]);
    let new_post = scale(1.0);
    let colour = if broken == 1 {
        BROKEN_COLOUR
    } else {
        &new_colour
    };
    let post = if broken == 3 { BROKEN_POST } else { &new_post };
    let g1 = graph_post(colour, post);
    r.request(&g1);
    assert_all(
        &r.frame(),
        [0.375, 0.25, 0.125],
        "the other nodes' current sources over the post's previous one",
    );
    let errors = r.rl.cache().errors().to_vec();
    assert!(
        matches!(&errors[..], [CompileError::Node { node: 3, key: 3, error: AssembleError::Compile(m) }] if m.contains("error")),
        "the error does not name the broken post: {errors:?}"
    );
    assert_eq!(
        r.rl.cache().last_valid(3),
        Some(Occupant::Custom(scale(0.5)))
    );
    assert_eq!(
        r.rl.cache().last_valid(1),
        Some(Occupant::Custom(new_colour.clone()))
    );
    let rendered = r.rl.cache().rendered().expect("rendered");
    assert_eq!(rendered.nodes()[3].occupant, Occupant::Custom(scale(0.5)));
    assert_eq!(r.rl.cache().live_keys(), &[0, 1, 2, 3, 4]);
    let g2 = graph_post(&new_colour, &new_post);
    r.request(&g2);
    assert!(r.rl.cache().errors().is_empty());
    assert_all(&r.frame(), [0.75, 0.5, 0.25], "fixed");
}

#[test]
fn node_failure_isolation_keeps_the_broken_nodes_previous_source() {
    check_isolation(3);
}

negative_control!(
    node_failure_isolation_keeps_the_broken_nodes_previous_source,
    "a broken colour keeps the previous colour, not the current one the check expects",
    expected = "the other nodes' current sources",
    check_isolation(1)
);

/// Two nodes broken at once each keep their previous source; a failure that only their combination makes surfaces
/// as the stain's, the previous pipeline kept.
fn check_two_broken(second: &str) {
    let mut r = rig();
    let g0 = graph_post(&flat([0.25, 0.5, 0.75]), &scale(0.5));
    r.request(&g0);
    let previous = Arc::clone(r.rl.cache().current().expect("compiled"));
    r.request(&graph_post(BROKEN_COLOUR, second));
    let errors = r.rl.cache().errors().to_vec();
    assert!(
        matches!(
            &errors[..],
            [
                CompileError::Node { node: 1, .. },
                CompileError::Node { node: 3, .. }
            ]
        ),
        "both broken nodes are not surfaced: {errors:?}"
    );
    assert!(Arc::ptr_eq(
        r.rl.cache().current().expect("current"),
        &previous
    ));
    assert_eq!(
        r.rl.cache().last_valid(1),
        Some(Occupant::Custom(flat([0.25, 0.5, 0.75])))
    );
    assert_all(&r.frame(), [0.125, 0.25, 0.375], "both previous sources");
}

#[test]
fn node_failure_isolation_two_broken_nodes() {
    check_two_broken(BROKEN_POST);
}

negative_control!(
    node_failure_isolation_two_broken_nodes,
    "one broken node is not two",
    expected = "both broken nodes are not surfaced",
    check_two_broken(&scale(0.25))
);

/// A failure no single changed node explains: a colour and a post each valid with the other's previous source and not
/// with each other's current one (the post reads the colour's helper, `n1_helper`, whose type the colour changes). The
/// stain's error is surfaced and the previous pipeline kept.
fn check_unexplained(post_new: &str) {
    let mut r = rig();
    let colour = |ty: &str, one: &str| {
        format!(
            "fn helper() -> {ty} {{ return {one}; }}\n\
             fn colour(ctx: Ctx) -> vec3<f32> {{ handles_validity(); return vec3<f32>(0.5, 0.25, 0.125) * helper(); }}"
        )
    };
    let post_old =
        "fn recolour(ctx: Ctx, rgb: vec3<f32>) -> vec3<f32> { return rgb * n1_helper(); }";
    r.request(&graph_post(&colour("f32", "1.0"), post_old));
    let previous = Arc::clone(r.rl.cache().current().expect("compiled"));
    assert_all(&r.frame(), [0.5, 0.25, 0.125], "the first stain");
    r.request(&graph_post(
        &colour("vec3<f32>", "vec3<f32>(1.0)"),
        post_new,
    ));
    assert!(
        matches!(r.rl.cache().errors(), [CompileError::Stain(_)]),
        "no stain error: {:?}",
        r.rl.cache().errors()
    );
    assert!(Arc::ptr_eq(
        r.rl.cache().current().expect("current"),
        &previous
    ));
    assert!(r.rl.cache().errors()[0]
        .to_string()
        .starts_with("the previous pipeline stays: "));
    assert_all(&r.frame(), [0.5, 0.25, 0.125], "the previous pipeline");
}

#[test]
fn node_failure_isolation_unexplained_failure_keeps_the_pipeline() {
    check_unexplained(
        "fn recolour(ctx: Ctx, rgb: vec3<f32>) -> vec3<f32> { return rgb * f32(n1_helper()); }",
    );
}

negative_control!(
    node_failure_isolation_unexplained_failure_keeps_the_pipeline,
    "a post valid with the new colour compiles whole",
    expected = "no stain error",
    check_unexplained(
        "fn recolour(ctx: Ctx, rgb: vec3<f32>) -> vec3<f32> { return rgb * n1_helper(); }"
    )
);

/// [`graph_post`] with the post unwired: `OUT` reads the combiner, so the post is not live and never compiles.
fn graph_post_unwired(colour: &str, post: &str) -> Vec<Node> {
    let mut g = graph_post(colour, post);
    g[4].inputs = vec![Some(2)];
    g
}

/// A post compiled with source P is unwired and edited to a broken B (`unwire`), then wired back: B never compiled, so
/// the post keeps P and the error is the node's. Without the unwiring, the edit is a valid ×0.25 that compiles live
/// and becomes the post's last valid source.
fn check_unwired_edit(unwire: bool) {
    let mut r = rig();
    let colour = flat([0.5, 0.25, 0.75]);
    r.request(&graph_post(&colour, &scale(0.5)));
    assert_all(&r.frame(), [0.25, 0.125, 0.375], "the post P");
    let edited = if unwire {
        graph_post_unwired(&colour, BROKEN_POST)
    } else {
        graph_post(&colour, &scale(0.25))
    };
    r.request(&edited);
    assert!(
        r.rl.cache().errors().is_empty(),
        "{:?}",
        r.rl.cache().errors()
    );
    r.request(&graph_post(&colour, BROKEN_POST));
    let errors = r.rl.cache().errors().to_vec();
    assert!(
        matches!(
            &errors[..],
            [CompileError::Node {
                node: 3,
                key: 3,
                ..
            }]
        ),
        "the rewired broken post is not the node's error: {errors:?}"
    );
    assert_all(
        &r.frame(),
        [0.25, 0.125, 0.375],
        "the post's last valid source P",
    );
    assert_eq!(
        r.rl.cache().last_valid(3),
        Some(Occupant::Custom(scale(0.5)))
    );
}

#[test]
fn node_failure_isolation_unwired_node_keeps_its_last_valid_source() {
    check_unwired_edit(true);
}

negative_control!(
    node_failure_isolation_unwired_node_keeps_its_last_valid_source,
    "a live valid edit becomes the post's last valid source",
    expected = "the post's last valid source P",
    check_unwired_edit(false)
);

/// Only a request that becomes current records its nodes as valid: a prepared preset sharing the colour's key, and a
/// request superseded before it swapped in, leave the colour's last valid source P, which a broken colour then falls
/// back to. Without the supersession (`supersede` false) the request becomes current and its colour is the fallback.
fn check_recorded_only_when_current(supersede: bool) {
    let mut r = rig();
    let p = flat([0.25, 0.5, 0.75]);
    r.request(&graph(&p));
    let preset = graph(&flat([0.75, 0.75, 0.75]));
    r.rl.cache()
        .prepare(&stain(&preset), &keys(&preset), Tier::FULL)
        .unwrap_or_else(|e| panic!("{e}"));
    r.rl.cache().wait();
    assert_eq!(
        r.rl.cache().last_valid(1),
        Some(Occupant::Custom(p.clone())),
        "a prepare recorded its colour as valid"
    );
    let later = graph(&flat([0.125, 0.125, 0.125]));
    let queued =
        r.rl.cache()
            .request(&stain(&later), &keys(&later), Tier::FULL)
            .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(queued, Requested::Queued);
    if supersede {
        assert_eq!(r.request(&graph(&p)), Requested::Hit);
    } else {
        r.rl.cache().wait();
    }
    r.request(&graph(BROKEN_COLOUR));
    let errors = r.rl.cache().errors().to_vec();
    assert!(
        matches!(
            &errors[..],
            [CompileError::Node {
                node: 1,
                key: 1,
                ..
            }]
        ),
        "{errors:?}"
    );
    assert_all(
        &r.frame(),
        [0.25, 0.5, 0.75],
        "the colour's last valid source P",
    );
}

#[test]
fn node_failure_isolation_only_a_current_request_records_last_valid() {
    check_recorded_only_when_current(true);
}

negative_control!(
    node_failure_isolation_only_a_current_request_records_last_valid,
    "a request that becomes current records its colour",
    expected = "the colour's last valid source P",
    check_recorded_only_when_current(false)
);

// ── REQ-RENDER-006: debug views baked per field, the compositor ─────────────────────────────────────────────────

/// A view of `field`: its built-in source into a colour showing the field on the grey ramp.
fn view_of(field: &str) -> Option<Vec<Node>> {
    let mut g = graph("fn colour(ctx: Ctx) -> vec3<f32> { handles_validity(); return ramp_grey(ctx.inputs[0].x); }");
    g[0].occupant = Occupant::Field(field.to_owned());
    Some(g)
}

/// Two fields' views bake on demand, each its own source and pipeline; selecting one again is a hit; no source
/// switches over fields.
fn check_debug_views(generator: fn(&str) -> Option<Vec<Node>>) {
    let mut r = rig();
    let fields = assemble::source_fields().unwrap_or_else(|e| panic!("{e}"));
    let (a, b) = (&fields[0], &fields[1]);
    let mut views = DebugViews::new(generator);
    assert_eq!(views.baked(), 0, "a view baked before its selection");
    assert_eq!(
        views.select(a, r.rl.cache(), Tier::FULL),
        Ok(Requested::Queued)
    );
    r.rl.cache().wait();
    let ka = r.rl.cache().current().expect("a").key();
    assert_eq!(views.baked(), 1);
    views
        .select(b, r.rl.cache(), Tier::FULL)
        .unwrap_or_else(|e| panic!("{e}"));
    r.rl.cache().wait();
    let kb = r.rl.cache().current().expect("b").key();
    assert_ne!(ka, kb, "two fields share a pipeline");
    assert_eq!(
        views.select(a, r.rl.cache(), Tier::FULL),
        Ok(Requested::Hit)
    );
    assert_eq!(views.baked(), 2);
    assert_eq!(r.rl.cache().compiles(), 2);
    for (k, other) in [(ka, b), (kb, a)] {
        let source = r.rl.cache().get(k).expect("compiled").source().to_owned();
        assert!(!source.contains("switch"), "a view's source switches");
        assert!(
            !source.contains(&format!("ctx.sample.{other})")),
            "a view's source reads another field"
        );
    }
    assert_eq!(
        views.select("no_such_field", r.rl.cache(), Tier::FULL),
        Err(BakeError::Stain(
            assemble::declaration(Kind::Source, &Occupant::Field("no_such_field".into()))
                .expect_err("no field")
        ))
    );
    let (_, keys) = views.bake(a).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(keys, view_keys(a, 4).as_slice());
    assert!(keys.iter().all(|k| k >> 63 == 1), "a view key below 2^63");
    assert_ne!(view_keys(a, 4), view_keys(b, 4));
    let mut none = DebugViews::new(|_: &str| None);
    assert_eq!(
        none.select(a, r.rl.cache(), Tier::FULL),
        Err(BakeError::NoView(a.clone()))
    );
    assert_eq!(
        BakeError::NoView("x".into()).to_string(),
        "the catalogue has no view of `x`"
    );
}

#[test]
fn debug_bake_one_pipeline_per_field_on_demand() {
    check_debug_views(view_of);
}

negative_control!(
    debug_bake_one_pipeline_per_field_on_demand,
    "a generator giving every field the same view gives one pipeline",
    expected = "two fields share a pipeline",
    check_debug_views(|_| view_of("ftle"))
);

/// The blur's uniform words, and its refusals.
fn check_blur_words(taps: usize) {
    let w = blur_words(Direction::Across, &[0.5, 0.25], 0).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(w.len(), 4 + MAX_TAPS);
    assert_eq!(&w[..6], &[1, 0, 2, 0, 0.5f32.to_bits(), 0.25f32.to_bits()]);
    assert!(w[6..].iter().all(|&x| x == 0));
    let d = blur_words(Direction::Down, &[1.0], 0).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(&d[..5], &[0, 1, 1, 0, 1.0f32.to_bits()]);
    assert!(blur_words(Direction::Down, &[], 0).is_err());
    assert!(blur_words(Direction::Down, &[f32::NAN], 0).is_err());
    assert!(
        blur_words(Direction::Down, &vec![0.0; taps], 0).is_ok(),
        "{taps} taps refused"
    );
    assert!(blur_words(Direction::Down, &[0.0; MAX_TAPS + 1], 0).is_err());
}

#[test]
fn compositor_blur_words() {
    check_blur_words(MAX_TAPS);
}

negative_control!(
    compositor_blur_words,
    "one more than the most taps is refused",
    expected = "taps refused",
    check_blur_words(MAX_TAPS + 1)
);

/// The compositor's passes on a one-pixel spot: the backdrop copies it, the blur spreads it across and down with the
/// weights `(0.5, 0.25)`, and the composite shows the backdrop where the fresh layer has nothing.
fn check_compositor(weights: &[f32]) {
    let h = GpuHarness::new().expect("a GPU device");
    let device = h.device();
    let compositor = Compositor::new(device, LAYER_FORMAT).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(compositor.target_format(), LAYER_FORMAT);
    let layers = compositor.layers(device, W, H);
    assert_eq!(layers.size(), (W, H));
    let texture = |usage| {
        device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: W,
                height: H,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: LAYER_FORMAT,
            usage,
            view_formats: &[],
        })
    };
    let spot = texture(wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST);
    let mut texels = vec![0u8; (W * H * 4) as usize];
    // The spot at (1, 0): white, opaque.
    texels[4..8].copy_from_slice(&[255, 255, 255, 255]);
    h.queue().write_texture(
        spot.as_image_copy(),
        &texels,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(W * 4),
            rows_per_image: Some(H),
        },
        wgpu::Extent3d {
            width: W,
            height: H,
            depth_or_array_layers: 1,
        },
    );
    let target = texture(wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC);
    let mut encoder = device.create_command_encoder(&Default::default());
    compositor
        .update_backdrop(
            device,
            h.queue(),
            &mut encoder,
            &layers,
            &spot.create_view(&Default::default()),
            weights,
            0,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    compositor.composite(
        &mut encoder,
        &layers,
        &target.create_view(&Default::default()),
    );
    h.queue().submit([encoder.finish()]);
    let got = read_texture(&h, &target);
    // Across: row 0 is (0.25, 0.5, 0.25, 0); down, edges clamped: row 1 takes 0.25 of row 0, row 0 keeps 0.5 + 0.25
    // (its clamped neighbour above is itself).
    let across = [0.25, 0.5, 0.25, 0.0];
    for y in 0..H as usize {
        for x in 0..W as usize {
            let v = across[x] * if y == 0 { 0.75 } else { 0.25 };
            let p = got[y * W as usize + x];
            let want = srgb8(v);
            assert!(
                p[0].abs_diff(want) <= 2,
                "pixel ({x}, {y}) is {p:?}; the blur gives linear {v} ({want})"
            );
            let alpha = (v * 255.0).round() as u8;
            assert!(p[3].abs_diff(alpha) <= 2, "pixel ({x}, {y}) alpha {}", p[3]);
        }
    }
    assert!(compositor
        .update_backdrop(
            device,
            h.queue(),
            &mut device.create_command_encoder(&Default::default()),
            &layers,
            layers.fresh(),
            &[],
            0,
        )
        .is_err());
}

#[test]
fn compositor_blur_and_composite() {
    check_compositor(&[0.5, 0.25]);
}

negative_control!(
    compositor_blur_and_composite,
    "without the blur the spot stays sharp",
    expected = "the blur gives",
    check_compositor(&[1.0])
);

/// A wgpu error made under [`checked`] is returned with its context, never sent to the device's uncaptured-error
/// handler; a clean call returns its value.
fn check_checked(usage: wgpu::BufferUsages) {
    let h = GpuHarness::new().expect("a GPU device");
    let device = h.device();
    let made = checked(device, "the probe", || {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 16,
            usage,
            mapped_at_creation: false,
        })
    });
    let err = made.expect_err("a buffer both map-read and map-write is refused");
    assert!(err.starts_with("the probe: "), "{err}");
    assert_eq!(checked(device, "fine", || 7), Ok(7));
}

#[test]
fn compositor_checked_returns_wgpu_errors() {
    check_checked(wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::MAP_WRITE);
}

negative_control!(
    compositor_checked_returns_wgpu_errors,
    "a valid buffer is no error",
    expected = "a buffer both map-read and map-write is refused",
    check_checked(wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST)
);

// ── REQ-TOOL-131: the frame record ──────────────────────────────────────────────────────────────────────────────

/// Profiler schema v1, the engine's checked-in JSON Schema (TASK-M0-17), read as a file: render never depends on the
/// engine (systems_architecture §7.1).
const SCHEMA_V1: &str = include_str!("../../engine/src/contract/schema/profile_v1.json");

/// A validator for a frame record: the schema with its root pointed at `$defs/frame`.
fn frame_validator() -> jsonschema::Validator {
    let mut schema: Value = serde_json::from_str(SCHEMA_V1).expect("profile_v1.json is not JSON");
    let root = schema.as_object_mut().expect("an object");
    root.remove("oneOf");
    root.insert("$ref".to_owned(), json!("#/$defs/frame"));
    jsonschema::validator_for(&schema).expect("profile_v1.json is not a JSON Schema")
}

/// N frames rendered with reporting on: N records, numbered in order, each valid against schema v1, each with the
/// colour and present stages timed and the rest zero; then reporting off: none reported, every frame still measured.
fn check_frame_records(reporting: bool) {
    const N: usize = 5;
    let mut r = rig();
    r.request(&graph(&flat([0.5, 0.5, 0.5])));
    r.rl.clock().set_reporting(reporting);
    assert_eq!(r.rl.clock().reporting(), reporting);
    let mut walls = Vec::new();
    for _ in 0..N {
        let t = std::time::Instant::now();
        r.rl.frame(&INPUTS, &r.view);
        walls.push(t.elapsed().as_secs_f64() * 1e3);
    }
    let records = r.rl.clock().take_reports();
    assert_eq!(
        records.len(),
        N,
        "{N} frames rendered, {} records reported",
        records.len()
    );
    let validator = frame_validator();
    for (i, rec) in records.iter().enumerate() {
        let line = serde_json::to_string(rec).expect("serialise");
        let value: Value = serde_json::from_str(&line).expect("JSON");
        if let Err(e) = validator.validate(&value) {
            panic!("frame {i} is not schema v1: {e}: {line}");
        }
        let back: FrameRecord = serde_json::from_str(&line).expect("reads back");
        assert_eq!(&back, rec);
        assert_eq!(rec.frame, i as u64);
        let ms = &rec.stage_ms;
        assert!(
            ms.colour > 0.0 && ms.present.is_some_and(|p| p > 0.0),
            "{ms:?}"
        );
        assert_eq!((ms.integrate, ms.reduce, ms.upload), (0.0, 0.0, 0.0));
        assert!(rec.frame_ms >= ms.colour + ms.present.unwrap_or(0.0));
        assert!(
            rec.frame_ms <= walls[i] && rec.frame_ms >= walls[i] / 4.0,
            "frame {i}: {} ms recorded in {} ms of wall clock",
            rec.frame_ms,
            walls[i]
        );
        let colour = rec.stages.get(Stage::Colour).expect("colour");
        assert_eq!(colour.scopes.len(), 1);
        assert_eq!(colour.scopes[0].name, "stain");
        assert_eq!(colour.scopes[0].ms, ms.colour);
        assert!(colour.events.is_empty(), "{:?}", colour.events);
        let present = rec.stages.get(Stage::Present).expect("present");
        assert_eq!(present.scopes[0].name, "composite");
        assert!(present.scopes[0].start_ms >= colour.scopes[0].start_ms + colour.scopes[0].ms);
        assert_eq!(
            (rec.quads_computed, rec.samples, rec.camera_delta),
            (0, 0, 0.0)
        );
    }
    r.rl.clock().set_reporting(false);
    r.rl.frame(&INPUTS, &r.view);
    assert!(
        r.rl.clock().take_reports().is_empty(),
        "reported with reporting off"
    );
    assert_eq!(r.rl.clock().last().expect("measured").frame, N as u64);
    assert_eq!(r.rl.clock().next_frame(), N as u64 + 1);
    assert_eq!(r.rl.binds(), 1, "the loop rebound a pipeline per frame");
}

#[test]
fn frame_record_n_frames_n_valid_records() {
    check_frame_records(true);
}

negative_control!(
    frame_record_n_frames_n_valid_records,
    "with reporting off, no record is reported",
    expected = "records reported",
    check_frame_records(false)
);

/// The clock: each stage's time and scopes add up; a present stage appears only when timed; an event records; and a
/// skipped colour pass is an event in a valid record.
fn check_timer(present: bool) {
    let clock = FrameClock::new(true);
    let mut t = clock.begin();
    let stages = [
        Stage::Integrate,
        Stage::Reduce,
        Stage::Colour,
        Stage::Upload,
    ];
    for (k, &s) in stages.iter().enumerate() {
        t.add(s, s.key(), k as f64, 1.0 + k as f64);
        t.add(s, "again", 10.0, 0.5);
    }
    if present {
        t.add(Stage::Present, "composite", 20.0, 2.0);
    }
    t.event(Stage::Upload, "ping", Some("detail".into()));
    let rec = t.record().clone();
    let ms = &rec.stage_ms;
    assert_eq!(
        [ms.integrate, ms.reduce, ms.colour, ms.upload],
        [1.5, 2.5, 3.5, 4.5]
    );
    for (k, &s) in stages.iter().enumerate() {
        let sec = rec.stages.get(s).expect("a stage");
        assert_eq!(sec.scopes.len(), 2);
        assert_eq!(sec.scopes[0].name, s.key());
        assert_eq!(sec.scopes[0].start_ms, k as f64);
    }
    assert_eq!(rec.stages.upload.events[0].name, "ping");
    assert_eq!(
        ms.present,
        Some(2.0),
        "a timed present stage is not in the record"
    );
    assert!(rec.stages.get(Stage::Present).is_some());
    let mut t = clock.begin();
    t.event(Stage::Present, "shown", None);
    assert_eq!(t.record().stage_ms.present, Some(0.0));
    assert_eq!(
        t.record().stages.present.as_ref().map(|p| p.events.len()),
        Some(1)
    );
    for s in [Stage::Integrate, Stage::Reduce, Stage::Colour] {
        t.event(s, "e", None);
    }
    let r = t.record();
    assert_eq!(
        [&r.stages.integrate, &r.stages.reduce, &r.stages.colour].map(|s| s.events.len()),
        [1, 1, 1]
    );
    let b = blank(9);
    assert_eq!(b.frame, 9);
    assert!(b.stage_ms.present.is_none() && b.stages.present.is_none());
    let empty = Stages {
        present: None,
        ..b.stages.clone()
    };
    assert!(empty.get(Stage::Present).is_none());
    assert_eq!(
        Stage::ALL.map(Stage::key),
        ["integrate", "reduce", "colour", "upload", "present"]
    );
    // A key schema v1 lets be null must be there: a record without `stage_ms.present` does not read.
    let mut v: Value = serde_json::to_value(&b).expect("serialise");
    v["stage_ms"]
        .as_object_mut()
        .expect("stage_ms")
        .remove("present");
    assert!(serde_json::from_value::<FrameRecord>(v).is_err());
}

#[test]
fn frame_record_timer_fills_each_stage() {
    check_timer(true);
}

negative_control!(
    frame_record_timer_fills_each_stage,
    "an untimed present stage is absent",
    expected = "a timed present stage is not in the record",
    check_timer(false)
);

/// A frame with no pipeline compiled clears the layer, records why as the colour stage's event `skipped`, and is a
/// valid record.
fn check_skipped(compile: bool) {
    let mut r = rig();
    if compile {
        r.request(&graph(&flat([0.5, 0.5, 0.5])));
    }
    r.rl.clock().set_reporting(true);
    let pixels = r.frame();
    let rec = r.rl.clock().take_reports().pop().expect("a record");
    let events = &rec.stages.colour.events;
    assert!(
        matches!(&events[..], [e] if e.name == "skipped" && e.detail.as_deref() == Some("no pipeline has compiled")),
        "no skip recorded: {events:?}"
    );
    assert!(pixels.iter().all(|p| *p == [0, 0, 0, 0]), "{pixels:?}");
    let value = serde_json::to_value(&rec).expect("serialise");
    assert!(frame_validator().validate(&value).is_ok());
}

#[test]
fn frame_record_skipped_colour_pass() {
    check_skipped(false);
}

negative_control!(
    frame_record_skipped_colour_pass,
    "a compiled pipeline draws, and skips nothing",
    expected = "no skip recorded",
    check_skipped(true)
);

/// The colour pass skips, and says why, when the sim buffers do not fit the pipeline: none set, or no word at a tier
/// with it. Setting them binds again.
fn check_buffer_skips(with_word: bool) {
    let mut r = rig();
    r.request(&graph(&flat([0.5, 0.5, 0.5])));
    r.rl.clock().set_reporting(true);
    r.rl.set_sim(r.simstate.clone(), with_word.then(|| r.word.clone()));
    r.frame();
    let rec = r.rl.clock().take_reports().pop().expect("a record");
    let detail = rec
        .stages
        .colour
        .events
        .first()
        .and_then(|e| e.detail.clone());
    assert_eq!(
        detail.as_deref(),
        Some("the stain's tier has_word = true; a word buffer was not given"),
        "no skip for a missing word"
    );
    assert_eq!(r.rl.binds(), 0);
    r.rl.set_sim(r.simstate.clone(), Some(r.word.clone()));
    assert_all(&r.frame(), [0.5, 0.5, 0.5], "with the word");
    assert_eq!(r.rl.binds(), 1);
    r.rl.set_sim(r.simstate.clone(), Some(r.word.clone()));
    r.frame();
    assert_eq!(r.rl.binds(), 2, "new sim buffers were not bound");
    let compiled = Arc::clone(r.rl.cache().current().expect("compiled"));
    assert!(compiled.sim_group(r.h.device(), &r.simstate, None).is_err());
    // A buffer the device cannot bind as storage: the wgpu error is the skip's reason, never a panic.
    let unbindable = r.h.device().create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: r.simstate.size(),
        usage: wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    r.rl.set_sim(unbindable, Some(r.word.clone()));
    r.frame();
    let rec = r.rl.clock().take_reports().pop().expect("a record");
    let detail = rec.stages.colour.events[0]
        .detail
        .clone()
        .unwrap_or_default();
    assert!(detail.starts_with("the stain's bind groups: "), "{detail}");
    assert_eq!(r.rl.binds(), 2);
    let h = GpuHarness::new().expect("a GPU device");
    let mut bare = RenderLoop::new(h.device(), h.queue(), LAYER_FORMAT, W, H)
        .unwrap_or_else(|e| panic!("{e}"));
    let g = graph(&flat([0.5, 0.5, 0.5]));
    bare.cache()
        .request(&stain(&g), &keys(&g), Tier::FULL)
        .unwrap_or_else(|e| panic!("{e}"));
    bare.cache().wait();
    bare.clock().set_reporting(true);
    let target = h.device().create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width: W,
            height: H,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: LAYER_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    bare.frame(&INPUTS, &target.create_view(&Default::default()));
    let rec = bare.clock().take_reports().pop().expect("a record");
    assert_eq!(
        rec.stages.colour.events[0].detail.as_deref(),
        Some("no sim buffers are set")
    );
}

#[test]
fn frame_record_skips_without_matching_buffers() {
    check_buffer_skips(false);
}

negative_control!(
    frame_record_skips_without_matching_buffers,
    "with the word given, nothing skips",
    expected = "no skip for a missing word",
    check_buffer_skips(true)
);

// ── RQ-227: the colour pass binds the ICDescriptor buffer for a stain that reads ctx.ic ─────────────────────────────

/// A stain whose colour is its sample's `ICDescriptor.rho_ratio`, in red.
const IC_COLOUR: &str =
    "fn colour(ctx: Ctx) -> vec3<f32> { handles_validity(); return vec3<f32>(ctx.ic.rho_ratio, 0.0, 0.0); }";

/// An `ICDescriptor` buffer of `W` × `H` descriptors, each with `rho_ratio` and every other member 1.
fn ic_buffer(h: &GpuHarness, rho_ratio: f32) -> wgpu::Buffer {
    use wgpu::util::DeviceExt;
    let ic = ledger::payload::structs()
        .into_iter()
        .find(|s| s.name == "ICDescriptor")
        .expect("the ICDescriptor");
    let mut bytes = Vec::new();
    for _ in 0..W * H {
        for m in &ic.members {
            let v = if m.name == "rho_ratio" {
                rho_ratio
            } else {
                1.0
            };
            for _ in 0..m.storage.size() / 4 {
                bytes.extend_from_slice(&v.to_le_bytes());
            }
        }
    }
    h.device()
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("ic"),
            contents: &bytes,
            usage: wgpu::BufferUsages::STORAGE,
        })
}

/// A stain reading `ctx.ic` draws its sample's descriptor once the `ICDescriptor` buffer is set (RQ-227), and its
/// pipeline refuses a sim group without it; a stain that does not read it binds none.
fn check_ic_drawn(rho_ratio: f32) {
    let mut r = rig();
    r.request(&graph(IC_COLOUR));
    let compiled = Arc::clone(r.rl.cache().current().expect("compiled"));
    assert!(compiled.reads_ic(), "the stain reads ctx.ic");
    assert!(
        compiled
            .sim_group(r.h.device(), &r.simstate, Some(&r.word))
            .is_err(),
        "a stain reading ctx.ic was bound without the ICDescriptor buffer"
    );
    r.rl.set_ic(ic_buffer(&r.h, rho_ratio));
    assert_all(&r.frame(), [0.5, 0.0, 0.0], "ctx.ic.rho_ratio");
    r.request(&graph(&flat([0.25, 0.25, 0.25])));
    let plain = Arc::clone(r.rl.cache().current().expect("compiled"));
    assert!(!plain.reads_ic(), "a stain that does not read ctx.ic");
    assert!(
        plain
            .sim_group(r.h.device(), &r.simstate, Some(&r.word))
            .is_ok(),
        "a stain that does not read ctx.ic needs no ICDescriptor buffer"
    );
}

#[test]
fn colour_pass_binds_the_icdescriptor_for_ctx_ic() {
    check_ic_drawn(0.5);
}

negative_control!(
    colour_pass_binds_the_icdescriptor_for_ctx_ic,
    "a buffer whose rho_ratio is 0.25 draws another red",
    expected = "ctx.ic.rho_ratio",
    check_ic_drawn(0.25)
);

mod runtime_cache {
    use std::sync::Arc;

    use ledger::gen::rust;
    use render::assemble::{self, Kind, Node, Occupant, Stain, Tier};
    use render::compositor::LAYER_FORMAT;
    use render::debug_bake::{view_keys, DebugViews};
    use render::frame_record::{FrameRecord, RenderLoop};
    use render::hot_reload::{ingest, Snippet};
    use render::pipeline_cache::{CompileError, FrameInputs, NodeKey, PipelineKey, Requested};
    use render::present::linear_to_srgb;
    use serde_json::Value;
    use validation::gpu::GpuHarness;
    use validation::negative_control;

    const W: u32 = 4;
    const H: u32 = 2;

    const INPUTS: FrameInputs = FrameInputs {
        ensemble: 0,
        ensemble_spread: 0.5,
        masses: [1.0, 1.0, 1.0],
        dt_macro: 0.01,
        delta_0: 1e-6,
        n_renorm: 8,
        horizon_steps: 100,
        delta_sync: 0.125,
    };

    // ── Graphs ───────────────────────────────────────────────────────────────────────────────────────────────────────

    fn colour_flat(rgb: [f32; 3]) -> String {
        format!(
            "fn colour(ctx: Ctx) -> vec3<f32> {{ handles_validity(); return vec3<f32>({:?}, {:?}, {:?}); }}",
            rgb[0], rgb[1], rgb[2]
        )
    }

    fn post_mul(k: f32) -> String {
        format!("fn recolour(ctx: Ctx, rgb: vec3<f32>) -> vec3<f32> {{ return rgb * {k:?}; }}")
    }

    fn post_add(o: f32) -> String {
        format!(
            "fn recolour(ctx: Ctx, rgb: vec3<f32>) -> vec3<f32> {{ return rgb + vec3<f32>({o:?}); }}"
        )
    }

    /// Syntax errors: a missing comma, a missing operand.
    const BAD_COLOUR: &str =
        "fn colour(ctx: Ctx) -> vec3<f32> { handles_validity(); return vec3<f32>(0.1, 0.2 0.3); }";
    const BAD_POST: &str = "fn recolour(ctx: Ctx, rgb: vec3<f32>) -> vec3<f32> { return rgb + ; }";

    fn n(kind: Kind, occupant: Occupant, inputs: &[Option<usize>]) -> Node {
        Node {
            kind,
            occupant,
            inputs: inputs.to_vec(),
        }
    }

    /// Source (`field`) → colour (custom `colour`) → pass-through combiner → each post in order → OUT.
    fn chain(field: &str, colour: &str, posts: &[&str]) -> Vec<Node> {
        let mut g = vec![
            n(Kind::Source, Occupant::Field(field.into()), &[]),
            n(Kind::Map, Occupant::Custom(colour.into()), &[Some(0)]),
            n(
                Kind::Combiner,
                Occupant::Named("pass_through".into()),
                &[Some(1), None],
            ),
        ];
        for p in posts {
            let prev = g.len() - 1;
            g.push(n(
                Kind::Map,
                Occupant::Custom((*p).into()),
                &[Some(prev), Some(0)],
            ));
        }
        let prev = g.len() - 1;
        g.push(n(Kind::Out, Occupant::None, &[Some(prev)]));
        g
    }

    fn stain(g: &[Node]) -> Stain {
        Stain::new(g.to_vec()).unwrap_or_else(|e| panic!("not a stain: {e}"))
    }

    fn seq_keys(g: &[Node], from: u64) -> Vec<NodeKey> {
        (from..from + g.len() as u64).collect()
    }

    // ── The rig ──────────────────────────────────────────────────────────────────────────────────────────────────────

    struct Rig {
        h: GpuHarness,
        rl: RenderLoop,
        target: wgpu::Texture,
        view: wgpu::TextureView,
        simstate: wgpu::Buffer,
        word: wgpu::Buffer,
    }

    fn simstate_bytes() -> usize {
        let s = ledger::payload::structs()
            .into_iter()
            .find(|s| s.name == "SimStateFTLE")
            .expect("the FTLE stored struct");
        rust::offsets(&s).1 as usize
    }

    fn rig() -> Rig {
        use wgpu::util::DeviceExt;
        let h = GpuHarness::new().expect("a GPU device");
        let mut rl = RenderLoop::new(h.device(), h.queue(), LAYER_FORMAT, W, H)
            .unwrap_or_else(|e| panic!("the render loop: {e}"));
        let target = h.device().create_texture(&wgpu::TextureDescriptor {
            label: Some("qa target"),
            size: wgpu::Extent3d {
                width: W,
                height: H,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: LAYER_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = target.create_view(&Default::default());
        let samples = (W * H) as usize;
        // A known, non-uniform byte pattern (a small LCG), so any write shows.
        let fill = |len: usize, seed: u32| -> Vec<u8> {
            let mut x = seed;
            (0..len)
                .map(|_| {
                    x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    (x >> 24) as u8
                })
                .collect()
        };
        let buf = |label: &str, contents: &[u8]| {
            h.device()
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some(label),
                    contents,
                    usage: wgpu::BufferUsages::STORAGE
                        | wgpu::BufferUsages::COPY_SRC
                        | wgpu::BufferUsages::COPY_DST,
                })
        };
        let simstate = buf("qa simstate", &fill(samples * simstate_bytes(), 11));
        let word = buf("qa word", &fill(samples * 16, 29));
        rl.set_sim(simstate.clone(), Some(word.clone()));
        Rig {
            h,
            rl,
            target,
            view,
            simstate,
            word,
        }
    }

    fn map(h: &GpuHarness, staging: &wgpu::Buffer) -> Vec<u8> {
        let slice = staging.slice(..);
        slice.map_async(wgpu::MapMode::Read, |r| r.expect("map"));
        h.device()
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("poll");
        let out = slice.get_mapped_range().expect("range").to_vec();
        staging.unmap();
        out
    }

    fn read_buffer(h: &GpuHarness, b: &wgpu::Buffer) -> Vec<u8> {
        let staging = h.device().create_buffer(&wgpu::BufferDescriptor {
            label: Some("qa readback"),
            size: b.size(),
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut enc = h.device().create_command_encoder(&Default::default());
        enc.copy_buffer_to_buffer(b, 0, &staging, 0, b.size());
        h.queue().submit([enc.finish()]);
        map(h, &staging)
    }

    fn read_target(h: &GpuHarness, t: &wgpu::Texture) -> Vec<[u8; 4]> {
        let row = 256u32;
        let staging = h.device().create_buffer(&wgpu::BufferDescriptor {
            label: Some("qa texture readback"),
            size: u64::from(row * H),
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut enc = h.device().create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            t.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &staging,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: Some(H),
                },
            },
            wgpu::Extent3d {
                width: W,
                height: H,
                depth_or_array_layers: 1,
            },
        );
        h.queue().submit([enc.finish()]);
        let bytes = map(h, &staging);
        let mut out = Vec::new();
        for y in 0..H as usize {
            for x in 0..W as usize {
                let at = y * row as usize + 4 * x;
                out.push([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
            }
        }
        out
    }

    impl Rig {
        fn draw(&mut self) -> Vec<[u8; 4]> {
            self.rl.frame(&INPUTS, &self.view);
            read_target(&self.h, &self.target)
        }

        fn sim(&self) -> (Vec<u8>, Vec<u8>) {
            (
                read_buffer(&self.h, &self.simstate),
                read_buffer(&self.h, &self.word),
            )
        }

        fn request_wait(&mut self, g: &[Node], keys: &[NodeKey]) -> Requested {
            let r = self
                .rl
                .cache()
                .request(&stain(g), keys, Tier::FULL)
                .unwrap_or_else(|e| panic!("request refused: {e}"));
            self.rl.cache().wait();
            r
        }
    }

    /// Every pixel shows linear `rgb`, opaque, through the sRGB layer, within one 8-bit step.
    fn expect_pixels(px: &[[u8; 4]], rgb: [f64; 3], what: &str) {
        let want = rgb.map(|v| (linear_to_srgb(v) * 255.0).round() as u8);
        for (i, p) in px.iter().enumerate() {
            let ok = (0..3).all(|c| p[c].abs_diff(want[c]) <= 1) && p[3] == 255;
            assert!(
                ok,
                "{what}: pixel {i} is {p:?}, want {want:?} (linear {rgb:?})"
            );
        }
    }

    /// A colour the binary cannot know when it was built: from the clock and the process id, in [0.1, 0.9].
    fn runtime_rgb() -> [f32; 3] {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos() as u64
            ^ u64::from(std::process::id());
        let c = |shift: u32| 0.1 + 0.8 * (((nanos >> shift) & 0xff) as f32 / 255.0);
        [c(0), c(8), c(16)]
    }

    #[derive(Clone, Copy, PartialEq)]
    enum SimFault {
        None,
        /// The word buffer is written while the snippets swap: the check must see it.
        WriteWord,
    }

    /// A stain whose colour reads the sim buffers draws a few frames; a snippet made at run time is ingested, compiled
    /// off the frame's path and swapped in, and draws its colour; a later snippet with a syntax error leaves it drawing.
    /// The stored `SimState` and word buffers are byte-identical at the end.
    fn check_runtime_snippet(fault: SimFault) {
        let mut r = rig();
        let before = r.sim();
        let reads =
            "fn colour(ctx: Ctx) -> vec3<f32> { handles_validity(); let f = ctx.inputs[0]; \
                     return vec3<f32>(fract(abs(f.x)), fract(abs(ctx.sample.ftle)), 0.5); }";
        let mut g = chain("ftle", reads, &[]);
        let keys = seq_keys(&g, 1);
        r.request_wait(&g, &keys);
        for _ in 0..3 {
            r.draw();
        }
        let rgb = runtime_rgb();
        let text = Snippet::Source(colour_flat(rgb))
            .text()
            .expect("in-memory text");
        let s = ingest(&mut g, 1, &text).unwrap_or_else(|e| panic!("ingest: {e}"));
        assert_eq!(g[1].occupant, Occupant::Custom(text.clone()));
        if fault == SimFault::WriteWord {
            r.h.queue().write_buffer(&r.word, 8, &[0xa5; 4]);
        }
        r.rl.cache()
            .request(&s, &keys, Tier::FULL)
            .unwrap_or_else(|e| panic!("{e}"));
        r.rl.cache().wait();
        let rgb64 = rgb.map(f64::from);
        expect_pixels(&r.draw(), rgb64, "the runtime snippet");
        let body = format!("vec3<f32>({:?}, {:?}, {:?})", rgb[0], rgb[1], rgb[2]);
        let current = Arc::clone(r.rl.cache().current().expect("swapped in"));
        assert!(
            current.source().contains(&body) && current.source().contains("fn shade"),
            "the compiled source is not the stain assembled with the runtime snippet"
        );
        assert!(
            r.rl.cache().errors().is_empty(),
            "{:?}",
            r.rl.cache().errors()
        );
        let s = ingest(&mut g, 1, BAD_COLOUR).unwrap_or_else(|e| panic!("ingest: {e}"));
        r.rl.cache()
            .request(&s, &keys, Tier::FULL)
            .unwrap_or_else(|e| panic!("{e}"));
        r.rl.cache().wait();
        assert!(
            !r.rl.cache().errors().is_empty(),
            "a broken snippet surfaced no error"
        );
        expect_pixels(&r.draw(), rgb64, "after a broken snippet");
        let after = r.sim();
        assert!(before.0 == after.0, "qa: the SimState buffer changed");
        assert!(before.1 == after.1, "qa: the word buffer changed");
    }

    #[test]
    fn runtime_snippet_runtime_made_colour_leaves_sim_buffers() {
        check_runtime_snippet(SimFault::None);
    }

    negative_control!(
        runtime_snippet_runtime_made_colour_leaves_sim_buffers,
        "a write to the word buffer shows",
        expected = "qa: the word buffer changed",
        check_runtime_snippet(SimFault::WriteWord)
    );

    /// 64-bit FNV-1a, written here from its definition.
    fn fnv1a(bytes: &[u8]) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for &b in bytes {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
        h
    }

    /// 64-bit FNV-1 (multiply, then xor): the wrong hash, for the control.
    fn fnv1(bytes: &[u8]) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for &b in bytes {
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
            h ^= u64::from(b);
        }
        h
    }

    /// The key is FNV-1a of the canonical text; A, B, A, B compile twice and hit twice, drawing the right colour each
    /// time; the same stain under other node keys is the same pipeline; and a request is asynchronous: until the cache
    /// polls, the previous pipeline stays current.
    fn check_key_and_hits(hash: fn(&[u8]) -> u64) {
        let mut r = rig();
        let (ca, cb) = ([0.25f32, 0.5, 0.75], [0.75f32, 0.25, 0.5]);
        let ga = chain("ftle", &colour_flat(ca), &[&post_mul(0.5)]);
        let gb = chain("ftle", &colour_flat(cb), &[&post_mul(0.5)]);
        for g in [&ga, &gb] {
            let s = stain(g);
            let text = s.canonical().text();
            assert_ne!(
                fnv1a(text.as_bytes()),
                fnv1(text.as_bytes()),
                "FNV-1 and FNV-1a agree"
            );
            assert_eq!(
                PipelineKey::new(&s, Tier::FULL).fragment,
                hash(text.as_bytes()),
                "the fragment key is not the FNV-1a hash of the canonical form {text}"
            );
        }
        let ka = PipelineKey::new(&stain(&ga), Tier::FULL);
        let kb = PipelineKey::new(&stain(&gb), Tier::FULL);
        assert_ne!(ka, kb, "two stains share a key");

        let keys_a = seq_keys(&ga, 0);
        assert_eq!(r.request_wait(&ga, &keys_a), Requested::Queued);
        let pa = Arc::clone(r.rl.cache().current().expect("A compiled"));
        let half = |c: [f32; 3]| c.map(|v| f64::from(v) * 0.5);
        expect_pixels(&r.draw(), half(ca), "A");

        // Asynchronous: B queued, A still current until the cache takes the worker's answer.
        let q = r.rl.cache().request(&stain(&gb), &keys_a, Tier::FULL);
        assert_eq!(q, Ok(Requested::Queued));
        assert!(
            Arc::ptr_eq(r.rl.cache().current().expect("current"), &pa),
            "the request swapped before the cache polled"
        );
        // The frame's side polls without waiting; the poll that takes the worker's answer says the pipeline changed, and the
        // polls after it that nothing changed.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
        let mut said = false;
        while r.rl.cache().current().expect("current").key() != kb {
            assert!(std::time::Instant::now() < deadline, "B never swapped in");
            said = r.rl.cache().poll();
            if r.rl.cache().current().expect("current").key() != kb {
                assert!(!said, "a poll said the pipeline changed and it did not");
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }
        assert!(said, "the poll that swapped B in said nothing changed");
        assert!(
            !r.rl.cache().poll(),
            "a poll with nothing new said the pipeline changed"
        );
        assert_eq!(r.rl.cache().current().expect("B").key(), kb);
        expect_pixels(&r.draw(), half(cb), "B");
        assert_eq!(r.rl.cache().compiles(), 2);

        for (g, k, c) in [(&ga, ka, ca), (&gb, kb, cb)] {
            let got =
                r.rl.cache()
                    .request(&stain(g), &keys_a, Tier::FULL)
                    .unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(
                got,
                Requested::Hit,
                "a stain compiled before missed the cache"
            );
            assert_eq!(r.rl.cache().current().expect("hit").key(), k);
            expect_pixels(&r.draw(), half(c), "after a hit");
        }
        // The same stain under other node keys: the keys are not in the fragment key.
        let other_keys = vec![900, 17, 4_000_000, 3, 55];
        assert_eq!(
            r.rl.cache().request(&stain(&ga), &other_keys, Tier::FULL),
            Ok(Requested::Hit)
        );
        assert!(Arc::ptr_eq(r.rl.cache().current().expect("hit"), &pa));
        assert_eq!(r.rl.cache().compiles(), 2, "a hit compiled");
    }

    #[test]
    fn fragment_cache_fnv1a_key_hits_and_async_swap() {
        check_key_and_hits(fnv1a);
    }

    negative_control!(
        fragment_cache_fnv1a_key_hits_and_async_swap,
        "FNV-1 (multiply first) is not the key",
        expected = "is not the FNV-1a hash",
        check_key_and_hits(fnv1)
    );

    /// A stain that fails to compile with no last valid source to fall back on (its nodes' keys are new) keeps the
    /// previous pipeline, frame after frame, surfaces the error, and enters nothing in the cache under its key.
    fn check_failure_keeps(next_colour: &str) {
        let mut r = rig();
        let good = [0.5f32, 0.75, 0.25];
        let g0 = chain("ftle", &colour_flat(good), &[]);
        r.request_wait(&g0, &seq_keys(&g0, 0));
        let previous = Arc::clone(r.rl.cache().current().expect("compiled"));
        let g1 = chain("ftle", next_colour, &[]);
        let s1 = stain(&g1);
        r.request_wait(&g1, &seq_keys(&g1, 1000));
        assert!(
            Arc::ptr_eq(r.rl.cache().current().expect("current"), &previous),
            "qa: the previous pipeline was replaced"
        );
        assert!(
            !r.rl.cache().errors().is_empty(),
            "a failed compile surfaced no error"
        );
        assert!(r
            .rl
            .cache()
            .get(PipelineKey::new(&s1, Tier::FULL))
            .is_none());
        for _ in 0..3 {
            expect_pixels(&r.draw(), good.map(f64::from), "the previous pipeline");
        }
    }

    #[test]
    fn fragment_cache_failed_compile_keeps_previous() {
        check_failure_keeps(BAD_COLOUR);
    }

    negative_control!(
        fragment_cache_failed_compile_keeps_previous,
        "a valid stain does replace it",
        expected = "qa: the previous pipeline was replaced",
        check_failure_keeps(&colour_flat([0.125, 0.125, 0.125]))
    );

    /// Which node a control breaks instead of the first post.
    #[derive(Clone, Copy, PartialEq)]
    enum Broken {
        FirstPost,
        Colour,
    }

    /// colour → post `×k` → post `+o`, keyed by arbitrary node ids. All three edited at once, the `×k` post given a
    /// syntax error: the picture is the new colour, the old `×k`, the new `+o`, and the error names the post's key. Edited
    /// again, the post still broken: it still keeps its old source. Fixed: everything current, no error.
    fn check_isolation(broken: Broken) {
        let mut r = rig();
        let keys: Vec<NodeKey> = vec![907, 13, 4242, 77_777, 5, 31];
        let g0 = chain(
            "ftle",
            &colour_flat([0.5, 0.25, 0.75]),
            &[&post_mul(0.5), &post_add(0.0)],
        );
        r.request_wait(&g0, &keys);
        expect_pixels(&r.draw(), [0.25, 0.125, 0.375], "the first stain");

        let (colour1, post1) = if broken == Broken::Colour {
            (BAD_COLOUR.to_owned(), post_mul(1.0))
        } else {
            (colour_flat([0.75, 0.5, 0.25]), BAD_POST.to_owned())
        };
        let g1 = chain("ftle", &colour1, &[&post1, &post_add(0.125)]);
        r.request_wait(&g1, &keys);
        // 0.75·0.5 + 0.125, 0.5·0.5 + 0.125, 0.25·0.5 + 0.125
        expect_pixels(
            &r.draw(),
            [0.5, 0.375, 0.25],
            "the post's previous source, the others' current ones",
        );
        let errs = r.rl.cache().errors().to_vec();
        assert!(
            matches!(&errs[..], [CompileError::Node { key: 77_777, .. }]),
            "the error does not name the broken post's key: {errs:?}"
        );
        assert!(!errs[0].to_string().is_empty());

        let g2 = chain(
            "ftle",
            &colour_flat([0.25, 0.75, 0.5]),
            &[BAD_POST, &post_add(0.125)],
        );
        r.request_wait(&g2, &keys);
        expect_pixels(&r.draw(), [0.25, 0.5, 0.375], "edited again, still broken");
        assert!(
            matches!(
                r.rl.cache().errors(),
                [CompileError::Node { key: 77_777, .. }]
            ),
            "the still-broken post's error is not surfaced: {:?}",
            r.rl.cache().errors()
        );

        let g3 = chain(
            "ftle",
            &colour_flat([0.25, 0.75, 0.5]),
            &[&post_mul(1.0), &post_add(0.125)],
        );
        r.request_wait(&g3, &keys);
        assert!(
            r.rl.cache().errors().is_empty(),
            "{:?}",
            r.rl.cache().errors()
        );
        expect_pixels(&r.draw(), [0.375, 0.875, 0.625], "fixed");
    }

    #[test]
    fn node_failure_isolation_middle_of_three_edited_nodes() {
        check_isolation(Broken::FirstPost);
    }

    negative_control!(
        node_failure_isolation_middle_of_three_edited_nodes,
        "a broken colour keeps the old colour, which is not the picture expected",
        expected = "the post's previous source, the others' current ones",
        check_isolation(Broken::Colour)
    );

    /// A generator's view of a field: the field's built-in source into a colour showing it.
    fn view(field: &str) -> Option<Vec<Node>> {
        Some(chain(
            field,
            "fn colour(ctx: Ctx) -> vec3<f32> { handles_validity(); return vec3<f32>(fract(abs(ctx.inputs[0].x))); }",
            &[],
        ))
    }

    /// The compositor is there at startup with nothing compiled: a frame presents. Three fields' views bake on selection,
    /// one each, each its own pipeline with no `switch`; selecting again is a hit. View-only display state (masses,
    /// spread, the ensemble count) changes neither the compile count nor the binding.
    fn check_views(generator: fn(&str) -> Option<Vec<Node>>) {
        let mut r = rig();
        assert_eq!(r.rl.cache().compiles(), 0, "something compiled at startup");
        r.draw();
        let rec = r.rl.clock().last().expect("a record").clone();
        assert!(
            rec.stage_ms.present.is_some(),
            "the compositor did not present before any stain compiled"
        );
        assert_eq!(r.rl.cache().compiles(), 0);

        let fields = assemble::source_fields().unwrap_or_else(|e| panic!("{e}"));
        assert!(fields.len() >= 3, "{fields:?}");
        let picked = [
            &fields[0],
            &fields[fields.len() / 2],
            &fields[fields.len() - 1],
        ];
        let mut views = DebugViews::new(generator);
        let mut keys = Vec::new();
        for (i, f) in picked.iter().enumerate() {
            assert_eq!(views.baked(), i, "a view baked before it was selected");
            assert_eq!(
                views.select(f, r.rl.cache(), Tier::FULL),
                Ok(Requested::Queued),
                "qa: two fields' views share a pipeline: {f}'s was compiled before its selection"
            );
            r.rl.cache().wait();
            let c = Arc::clone(r.rl.cache().current().expect("the view"));
            assert!(!c.source().contains("switch"), "{f}'s view switches");
            keys.push(c.key());
        }
        for i in 0..keys.len() {
            for j in 0..i {
                assert_ne!(keys[i], keys[j], "qa: two fields' views share a pipeline");
            }
        }
        assert_eq!(r.rl.cache().compiles(), 3);
        assert_eq!(
            views.select(picked[0], r.rl.cache(), Tier::FULL),
            Ok(Requested::Hit)
        );
        assert_eq!(r.rl.cache().current().expect("hit").key(), keys[0]);

        r.draw();
        let binds = r.rl.binds();
        for inputs in [
            FrameInputs {
                ensemble: 4,
                ..INPUTS
            },
            FrameInputs {
                masses: [1.0, 2.0, 3.0],
                ensemble_spread: 0.125,
                ..INPUTS
            },
        ] {
            r.rl.frame(&inputs, &r.view);
        }
        assert_eq!(r.rl.cache().compiles(), 3, "display state recompiled");
        assert_eq!(r.rl.binds(), binds, "display state rebound");
    }

    #[test]
    fn debug_bake_views_on_selection_compositor_at_startup() {
        check_views(view);
    }

    negative_control!(
        debug_bake_views_on_selection_compositor_at_startup,
        "one view for every field is one pipeline",
        expected = "qa: two fields' views share a pipeline",
        check_views(|_| view("ftle"))
    );

    /// A debug view's node keys keep their own last-valid state, apart from a user stain's 32-bit node ids: for every
    /// field and view size up to the post chain's bound, each key is at or above 2^63, and no two are equal.
    fn check_view_keys(keys_of: fn(&str, usize) -> Vec<NodeKey>) {
        let fields = assemble::source_fields().unwrap_or_else(|e| panic!("{e}"));
        for f in &fields {
            for len in 1..=12 {
                let ks = keys_of(f, len);
                assert_eq!(ks.len(), len);
                assert_eq!(ks, keys_of(f, len), "{f}'s view keys are not stable");
                for k in &ks {
                    assert!(
                        *k >= 1 << 63,
                        "qa: {f}'s view key {k:#x} can collide with a node id"
                    );
                }
            }
        }
        let distinct: std::collections::HashSet<NodeKey> =
            fields.iter().flat_map(|f| keys_of(f, 12)).collect();
        assert_eq!(
            distinct.len(),
            fields.len() * 12,
            "two view nodes share a key"
        );
    }

    #[test]
    fn debug_bake_view_keys_clear_of_node_ids() {
        check_view_keys(view_keys);
    }

    negative_control!(
        debug_bake_view_keys_clear_of_node_ids,
        "keys with the top bit cleared can collide with node ids",
        expected = "can collide with a node id",
        check_view_keys(|f, n| view_keys(f, n)
            .into_iter()
            .map(|k| k & !(1 << 63))
            .collect())
    );

    const SCHEMA_V1: &str = include_str!("../../engine/src/contract/schema/profile_v1.json");

    /// What a control does to each record before it is validated.
    #[derive(Clone, Copy, PartialEq)]
    enum Corrupt {
        None,
        NegativeFrameMs,
    }

    /// The whole schema, root `oneOf` and all: a frame line must be exactly one of its line kinds.
    fn validate_line(validator: &jsonschema::Validator, rec: &FrameRecord, corrupt: Corrupt) {
        let line = serde_json::to_string(rec).expect("serialise");
        assert!(!line.contains('\n'));
        let mut value: Value = serde_json::from_str(&line).expect("JSON");
        if corrupt == Corrupt::NegativeFrameMs {
            value["frame_ms"] = Value::from(-1.0);
        }
        assert!(
            validator.is_valid(&value),
            "qa: frame {} is not a schema-v1 frame line: {line}",
            rec.frame
        );
    }

    /// Two frames before anything compiles (skipped), then N = 7 drawn, reporting on: 9 records, numbered 0 to 8, each a
    /// valid line; the drawn ones time colour and present and nothing else. Reporting off for 3 frames reports none;
    /// on again, 2 frames report 2, numbered 12 and 13.
    fn check_records(corrupt: Corrupt) {
        let schema: Value = serde_json::from_str(SCHEMA_V1).expect("the schema is JSON");
        let validator = jsonschema::validator_for(&schema).expect("a JSON Schema");
        let mut r = rig();
        r.rl.clock().set_reporting(true);
        assert!(r.rl.clock().reporting(), "reporting did not turn on");
        r.draw();
        r.draw();
        let g = chain("ftle", &colour_flat([0.5, 0.5, 0.5]), &[]);
        r.request_wait(&g, &seq_keys(&g, 0));
        const N: usize = 7;
        for _ in 0..N {
            r.draw();
        }
        let recs = r.rl.clock().take_reports();
        assert_eq!(
            recs.len(),
            N + 2,
            "{} frames drew, {} records",
            N + 2,
            recs.len()
        );
        for (i, rec) in recs.iter().enumerate() {
            assert_eq!(rec.frame, i as u64);
            validate_line(&validator, rec, corrupt);
            assert!(rec.frame_ms > 0.0 && rec.frame_ms.is_finite());
            let ms = &rec.stage_ms;
            assert_eq!(
                (ms.integrate, ms.reduce, ms.upload),
                (0.0, 0.0, 0.0),
                "frame {i}"
            );
            assert!(ms.present.is_some_and(|p| p > 0.0), "frame {i}: {ms:?}");
            if i >= 2 {
                assert!(ms.colour > 0.0, "frame {i}: {ms:?}");
            }
        }
        r.rl.clock().set_reporting(false);
        assert!(!r.rl.clock().reporting(), "reporting did not turn off");
        for _ in 0..3 {
            r.draw();
        }
        assert!(
            r.rl.clock().take_reports().is_empty(),
            "reported with reporting off"
        );
        assert_eq!(r.rl.clock().last().expect("measured").frame, 11);
        r.rl.clock().set_reporting(true);
        r.draw();
        r.draw();
        let more = r.rl.clock().take_reports();
        assert_eq!(
            more.iter().map(|x| x.frame).collect::<Vec<_>>(),
            vec![12, 13]
        );
        for rec in &more {
            validate_line(&validator, rec, corrupt);
        }
    }

    #[test]
    fn frame_record_n_frames_n_schema_v1_lines() {
        check_records(Corrupt::None);
    }

    negative_control!(
        frame_record_n_frames_n_schema_v1_lines,
        "a negative frame_ms is not schema v1",
        expected = "qa: frame 0 is not a schema-v1 frame line",
        check_records(Corrupt::NegativeFrameMs)
    );
}

mod shared_pipeline_params {
    use render::assemble::{Kind, Node, Occupant, Stain, Tier};
    use render::compositor::LAYER_FORMAT;
    use render::frame_record::{Applied, RenderLoop};
    use render::pipeline_cache::{FrameInputs, NodeKey, PipelineKey, Requested};
    use render::present::linear_to_srgb;
    use validation::gpu::GpuHarness;
    use validation::negative_control;

    const W: u32 = 4;
    const H: u32 = 2;

    const INPUTS: FrameInputs = FrameInputs {
        ensemble: 0,
        ensemble_spread: 0.5,
        masses: [1.0, 1.0, 1.0],
        dt_macro: 0.01,
        delta_0: 1e-6,
        n_renorm: 8,
        horizon_steps: 100,
        delta_sync: 0.125,
    };

    /// A colour with two node uniforms (lowering Part 3: node params are uniforms): `gain` (default 0.5) and `tint`
    /// (default (1, 0.5, 0.25)), drawing `tint · gain`.
    const PARAM_COLOUR: &str = "// @uniform gain: f32 = 0.5 [0, 1]\n\
                                // @uniform tint: vec3<f32> = (1, 0.5, 0.25)\n\
                                fn colour(ctx: Ctx) -> vec3<f32> { return uniforms.tint * uniforms.gain; }";

    fn n(kind: Kind, occupant: Occupant, inputs: &[Option<usize>]) -> Node {
        Node {
            kind,
            occupant,
            inputs: inputs.to_vec(),
        }
    }

    /// Source (ftle) → colour (custom `colour`) → pass-through combiner → OUT.
    fn graph(colour: &str) -> Vec<Node> {
        vec![
            n(Kind::Source, Occupant::Field("ftle".into()), &[]),
            n(Kind::Map, Occupant::Custom(colour.into()), &[Some(0)]),
            n(
                Kind::Combiner,
                Occupant::Named("pass_through".into()),
                &[Some(1), None],
            ),
            n(Kind::Out, Occupant::None, &[Some(2)]),
        ]
    }

    fn stain(g: &[Node]) -> Stain {
        Stain::new(g.to_vec()).unwrap_or_else(|e| panic!("not a stain: {e}"))
    }

    fn flat(v: f32) -> String {
        format!("fn colour(ctx: Ctx) -> vec3<f32> {{ return vec3<f32>({v:?}); }}")
    }

    struct Rig {
        h: GpuHarness,
        rl: RenderLoop,
        target: wgpu::Texture,
        view: wgpu::TextureView,
    }

    fn rig() -> Rig {
        use wgpu::util::DeviceExt;
        let h = GpuHarness::new().expect("a GPU device");
        let mut rl = RenderLoop::new(h.device(), h.queue(), LAYER_FORMAT, W, H)
            .unwrap_or_else(|e| panic!("the render loop: {e}"));
        let target = h.device().create_texture(&wgpu::TextureDescriptor {
            label: Some("qa target"),
            size: wgpu::Extent3d {
                width: W,
                height: H,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: LAYER_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = target.create_view(&Default::default());
        // The colour reads no sim field, so zeroed buffers of a generous size bind.
        let buf = |label: &str, len: usize| {
            h.device()
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some(label),
                    contents: &vec![0u8; len],
                    usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                })
        };
        let samples = (W * H) as usize;
        let simstate = buf("qa simstate", samples * 1024);
        let word = buf("qa word", samples * 16);
        rl.set_sim(simstate, Some(word));
        Rig {
            h,
            rl,
            target,
            view,
        }
    }

    impl Rig {
        fn draw(&mut self) -> Vec<[u8; 4]> {
            self.rl.frame(&INPUTS, &self.view);
            let row = 256u32;
            let staging = self.h.device().create_buffer(&wgpu::BufferDescriptor {
                label: Some("qa readback"),
                size: u64::from(row * H),
                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let mut enc = self.h.device().create_command_encoder(&Default::default());
            enc.copy_texture_to_buffer(
                self.target.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: &staging,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(row),
                        rows_per_image: Some(H),
                    },
                },
                wgpu::Extent3d {
                    width: W,
                    height: H,
                    depth_or_array_layers: 1,
                },
            );
            self.h.queue().submit([enc.finish()]);
            let slice = staging.slice(..);
            slice.map_async(wgpu::MapMode::Read, |r| r.expect("map"));
            self.h
                .device()
                .poll(wgpu::PollType::wait_indefinitely())
                .expect("poll");
            let bytes = slice.get_mapped_range().expect("range").to_vec();
            staging.unmap();
            let mut out = Vec::new();
            for y in 0..H as usize {
                for x in 0..W as usize {
                    let at = y * row as usize + 4 * x;
                    out.push([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
                }
            }
            out
        }

        fn request(&mut self, g: &[Node], keys: &[NodeKey]) -> Requested {
            self.rl
                .cache()
                .request(&stain(g), keys, Tier::FULL)
                .unwrap_or_else(|e| panic!("request refused: {e}"))
        }
    }

    /// Every pixel shows linear `rgb`, opaque, through the sRGB layer, within one 8-bit step.
    fn expect_pixels(px: &[[u8; 4]], rgb: [f64; 3], what: &str) {
        let want = rgb.map(|v| (linear_to_srgb(v) * 255.0).round() as u8);
        for (i, p) in px.iter().enumerate() {
            let ok = (0..3).all(|c| p[c].abs_diff(want[c]) <= 1) && p[3] == 255;
            assert!(
                ok,
                "{what}: pixel {i} is {p:?}, want {want:?} (linear {rgb:?})"
            );
        }
    }

    // ── the requirement / 006: a hit draws its own stain's node uniforms ─────────────────────────────────────────────

    /// `tint · gain` at the default tint.
    fn tinted(gain: f64) -> [f64; 3] {
        [gain, 0.5 * gain, 0.25 * gain]
    }

    /// Three stains of one graph: A under keys 100.., B under 200.., C under 300.. (`shared_keys`, the control: all three
    /// under A's keys, so they are one stain and an edit on one is an edit on all). A's colour gain is set to 0.25 and
    /// drawn; B is made current by a hit, its gain set to 1.0 and not drawn; A, the stain last drawn, is made current
    /// again by a hit and drawn with its own gain; B is hit again and not drawn, then C is hit and drawn with its own gain,
    /// the default 0.5. Then the three are hit in the order A, B, C, B, A, C, A, each drawn with its own gain.
    /// One compile in all.
    fn check_hits_keep_own_params(shared_keys: bool) {
        let mut r = rig();
        let g = graph(PARAM_COLOUR);
        let ka: Vec<NodeKey> = (100..104).collect();
        let (kb, kc): (Vec<NodeKey>, Vec<NodeKey>) = if shared_keys {
            (ka.clone(), ka.clone())
        } else {
            ((200..204).collect(), (300..304).collect())
        };
        let stains = [(&ka, 0.25, "A"), (&kb, 1.0, "B"), (&kc, 0.5, "C")];

        assert_eq!(r.request(&g, &ka), Requested::Queued);
        assert!(r.rl.cache().wait(), "A did not swap in");
        assert_eq!(
            r.rl.set_param(ka[1], "gain", &[0.25])
                .unwrap_or_else(|e| panic!("{e}")),
            Applied::Now
        );
        expect_pixels(&r.draw(), tinted(0.25), "A after its edit");

        assert_eq!(r.request(&g, &kb), Requested::Hit, "B is A's pipeline");
        assert_eq!(
            r.rl.set_param(kb[1], "gain", &[1.0])
                .unwrap_or_else(|e| panic!("{e}")),
            Applied::Now
        );
        assert_eq!(r.request(&g, &ka), Requested::Hit, "A again");
        expect_pixels(
            &r.draw(),
            tinted(0.25),
            "A drew another stain's params, after B's undrawn edit",
        );
        assert_eq!(r.request(&g, &kb), Requested::Hit, "B again");
        assert_eq!(r.request(&g, &kc), Requested::Hit, "C is A's pipeline");
        expect_pixels(
            &r.draw(),
            tinted(0.5),
            "C drew another stain's params, after B's undrawn edit",
        );

        for i in [0, 1, 2, 1, 0, 2, 0] {
            let (k, gain, name) = stains[i];
            assert_eq!(r.request(&g, k), Requested::Hit, "{name} missed the cache");
            expect_pixels(
                &r.draw(),
                tinted(gain),
                &format!("{name} drew another stain's params"),
            );
        }
        assert_eq!(r.rl.cache().compiles(), 1, "a hit compiled");
    }

    #[test]
    fn fragment_cache_hits_of_one_pipeline_keep_their_own_params() {
        check_hits_keep_own_params(false);
    }

    negative_control!(
        fragment_cache_hits_of_one_pipeline_keep_their_own_params,
        "the three stains under one set of node keys are one stain: B's edit is C's",
        expected = "drew another stain's params",
        check_hits_keep_own_params(true)
    );

    // ── the requirement / lowering Part 4: a prepare always compiles; only the latest request is current ──────────────

    /// A stain of a flat grey `v / 32`, each `v` its own fragment key.
    fn grey(v: usize) -> Vec<Node> {
        graph(&flat(v as f32 / 32.0))
    }

    /// With X compiled and current: N = 6 requests (greys 0..6), each followed at once by a prepare (greys 10..16), are
    /// queued without waiting; then a hit for X (`end_hit`) or a seventh request (grey 6). After the wait: every prepare is
    /// in the cache and a request for it hits; the current pipeline is the last one asked for, X or grey 6, and drawn; no
    /// job is left. When the worker takes each job does not matter to any assertion. `missing`, the control, also checks
    /// a grey that was never prepared or requested (grey 20) as a prepare.
    fn check_prepares_survive(end_hit: bool, missing: bool) {
        const N: usize = 6;
        let mut r = rig();
        let keys: Vec<NodeKey> = (0..4).collect();
        let x = grey(31);
        assert_eq!(r.request(&x, &keys), Requested::Queued);
        assert!(r.rl.cache().wait(), "X did not swap in");
        let mut prepared: Vec<usize> = Vec::new();
        for v in 0..N {
            assert_eq!(r.request(&grey(v), &keys), Requested::Queued);
            r.rl.cache()
                .prepare(&stain(&grey(10 + v)), &keys, Tier::FULL)
                .unwrap_or_else(|e| panic!("{e}"));
            prepared.push(10 + v);
        }
        let last = if end_hit {
            assert_eq!(r.request(&x, &keys), Requested::Hit);
            31
        } else {
            assert_eq!(r.request(&grey(N), &keys), Requested::Queued);
            N
        };
        r.rl.cache().wait();
        assert_eq!(r.rl.cache().in_flight(), 0, "a job is left with the worker");
        let want = PipelineKey::new(&stain(&grey(last)), Tier::FULL);
        assert_eq!(
            r.rl.cache().current().expect("a current pipeline").key(),
            want,
            "an earlier request swapped in after the last"
        );
        expect_pixels(
            &r.draw(),
            [last as f64 / 32.0; 3],
            "the last request's colour",
        );
        if missing {
            prepared.push(20);
        }
        for v in prepared {
            let k = PipelineKey::new(&stain(&grey(v)), Tier::FULL);
            assert!(
                r.rl.cache().get(k).is_some(),
                "the prepare of grey {v} was skipped"
            );
        }
        let compiles = r.rl.cache().compiles();
        for v in 10..10 + N {
            assert_eq!(
                r.request(&grey(v), &keys),
                Requested::Hit,
                "a prepared stain missed"
            );
        }
        assert_eq!(
            r.rl.cache().compiles(),
            compiles,
            "a prepared stain compiled again"
        );
    }

    #[test]
    fn fragment_cache_prepares_survive_queued_requests_ending_in_a_request() {
        check_prepares_survive(false, false);
    }

    negative_control!(
        fragment_cache_prepares_survive_queued_requests_ending_in_a_request,
        "a stain never prepared is not in the cache",
        expected = "the prepare of grey 20 was skipped",
        check_prepares_survive(false, true)
    );

    #[test]
    fn fragment_cache_prepares_survive_queued_requests_ending_in_a_hit() {
        check_prepares_survive(true, false);
    }

    negative_control!(
        fragment_cache_prepares_survive_queued_requests_ending_in_a_hit,
        "a stain never prepared is not in the cache",
        expected = "the prepare of grey 20 was skipped",
        check_prepares_survive(true, true)
    );
}
