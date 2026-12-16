//! Other people's shaders: nothing from outside runs before it is allowed, and a lost GPU comes back with the node
//! that ran off. Pass criteria, written before the first run:
//!
//! 1. **Not compiled before allowed.** A colour source marked as from outside and not allowed, in a stain: the
//!    pipeline cache's current pipeline holds none of its code (its marker literal is absent from `source()`), the
//!    node is listed held as `Waiting` with the note `not allowed yet`, and the assembler refuses the same stain
//!    outright, with that note, on any path that did not hold it. A copy that differs only in its `// @name` waits too.
//!    After `allow`, the same request compiles a pipeline whose source holds the marker and the node is not held. A
//!    source nobody marked compiles at once.
//! 2. **A lost GPU comes back with the node off.** Frame one draws a flat colour from a custom node on device one.
//!    The device is destroyed (wgpu's loss, its callback sets the cache's flag; `mark_lost` stands in if the
//!    backend delivers none within 5 s, and the test says which). Then: a request is refused naming the loss;
//!    `recover` on device two returns exactly that node's key; the same request compiles a new pipeline (the compile
//!    count rises, nothing of device one is used); the node is held `Off` with the note `turned off: the GPU was
//!    lost`; the frame drawn on device two is, pixel for pixel, the frame of the stain whose node is empty, and not
//!    the node's colour.
//!
//! Each check has a control arm: the gate open, a recovery that leaves the node on, one that keeps the dead
//! device's pipelines.

use std::sync::{PoisonError, RwLock};
use std::time::{Duration, Instant};

use render::allow::{self, Standing};
use render::assemble::{self, Kind, Node, Occupant, Stain, Tier};
use render::compositor::LAYER_FORMAT;
use render::frame_record::RenderLoop;
use render::pipeline_cache::{FrameInputs, NodeKey, PipelineCache, Requested};
use validation::gpu::GpuHarness;

/// The process's one device, which the lost-device check destroys: it holds this alone, every other check shares it.
static DEVICE: RwLock<()> = RwLock::new(());
use validation::negative_control;

const W: u32 = 4;
const H: u32 = 2;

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

/// A colour source drawing the flat colour `v`, named `name`.
fn colour(v: &str, name: &str) -> String {
    format!(
        "// @name {name}\nfn colour(ctx: Ctx) -> vec3<f32> {{ handles_validity(); return vec3<f32>({v}, {v}, {v}); }}"
    )
}

fn node(kind: Kind, occupant: Occupant, inputs: &[Option<usize>]) -> Node {
    Node {
        kind,
        occupant,
        inputs: inputs.to_vec(),
    }
}

fn graph(colour: Occupant) -> Vec<Node> {
    vec![
        node(Kind::Source, Occupant::Field("ftle".into()), &[]),
        node(Kind::Map, colour, &[Some(0)]),
        node(
            Kind::Combiner,
            Occupant::Named("pass_through".into()),
            &[Some(1), None],
        ),
        node(Kind::Out, Occupant::None, &[Some(2)]),
    ]
}

fn stain(g: &[Node]) -> Stain {
    Stain::new(g.to_vec()).unwrap_or_else(|e| panic!("{e}"))
}

fn keys(g: &[Node]) -> Vec<NodeKey> {
    (0..g.len() as u64).collect()
}

/// The first criterion. `open`: the gate is open, as a build that never asked would have it.
fn check_not_compiled_before_allowed(open: bool) {
    let _shared = DEVICE.read().unwrap_or_else(PoisonError::into_inner);
    // The gate's state is the process's: each arm has its own sources.
    let (lit, own_lit) = if open {
        ("0.7392", "0.2518")
    } else {
        ("0.7391", "0.2517")
    };
    let h = GpuHarness::new().expect("a GPU device");
    let mut cache = PipelineCache::new(h.device());
    let text = colour(lit, "imported one");
    // Open: the import never marked the source, as a path that forgot to ask would leave it.
    if !open {
        allow::mark_outside(&text);
    }
    let g = graph(Occupant::Custom(text.clone()));
    let asked = stain(&g);
    let request = |cache: &mut PipelineCache| {
        let r = cache.request(&asked, &keys(&g), Tier::FULL);
        assert_eq!(r.map(|_| ()), Ok(()));
        cache.wait();
    };
    request(&mut cache);
    let current = cache
        .current()
        .expect("a pipeline: the stain with the node at its default");
    assert!(
        !current.source().contains(lit),
        "the waiting source was compiled before it was allowed"
    );
    assert_eq!(cache.held().len(), 1, "one node held");
    assert_eq!(cache.held()[0].kind, Kind::Map);
    assert_eq!(cache.held()[0].standing, Standing::Waiting);
    assert_eq!(cache.held()[0].note(), "not allowed yet");
    let refused = assemble::assemble(&asked, Tier::FULL)
        .err()
        .map(|e| e.to_string());
    assert_eq!(
        refused.as_deref(),
        Some("not allowed yet"),
        "the assembler refuses a waiting source on a path that did not hold it"
    );
    // A copy under another name is the same source.
    let renamed = colour(lit, "another name");
    assert_eq!(
        allow::standing(&renamed),
        Standing::Waiting,
        "a label edit asks nothing new"
    );
    let compiles = cache.compiles();
    allow::allow(&text);
    request(&mut cache);
    assert!(cache.held().is_empty(), "allowed, the node is not held");
    assert!(
        cache.current().is_some_and(|c| c.source().contains(lit)),
        "allowed, the source compiles"
    );
    assert_eq!(cache.compiles(), compiles + 1, "one more pipeline");
    // A source nobody marked is the owner's own.
    let own = colour(own_lit, "mine");
    let g2 = graph(Occupant::Custom(own));
    let r = cache.request(&stain(&g2), &keys(&g2), Tier::FULL);
    assert_eq!(r, Ok(Requested::Queued));
    cache.wait();
    assert!(cache.held().is_empty());
    assert!(cache
        .current()
        .is_some_and(|c| c.source().contains(own_lit)));
}

#[test]
fn other_peoples_shaders_not_compiled_before_allowed() {
    check_not_compiled_before_allowed(false);
}

negative_control!(
    other_peoples_shaders_not_compiled_before_allowed,
    "the gate open",
    expected = "the waiting source was compiled before it was allowed",
    check_not_compiled_before_allowed(true),
);

/// One device's rig: the loop, its target and the sim buffers.
struct Rig {
    rl: RenderLoop,
    target: wgpu::Texture,
    view: wgpu::TextureView,
    h: GpuHarness,
}

fn rig() -> Rig {
    let h = GpuHarness::new().expect("a GPU device");
    let rl = RenderLoop::new(h.device(), h.queue(), LAYER_FORMAT, W, H)
        .unwrap_or_else(|e| panic!("{e}"));
    let (target, view) = target(&h);
    let mut r = Rig {
        rl,
        target,
        view,
        h,
    };
    r.set_sim();
    r
}

fn target(h: &GpuHarness) -> (wgpu::Texture, wgpu::TextureView) {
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
    (target, view)
}

impl Rig {
    fn set_sim(&mut self) {
        use wgpu::util::DeviceExt;
        let size = ledger::payload::structs()
            .into_iter()
            .find(|s| s.name == "SimStateFTLE")
            .map(|s| ledger::gen::rust::offsets(&s).1 as usize)
            .expect("the FTLE stored variant");
        let samples = (W * H) as usize;
        let buffer = |label: &str, n: usize| {
            let bytes: Vec<u8> = (0..n).map(|i| (i as u8).wrapping_mul(31)).collect();
            self.h
                .device()
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some(label),
                    contents: &bytes,
                    usage: wgpu::BufferUsages::STORAGE
                        | wgpu::BufferUsages::COPY_SRC
                        | wgpu::BufferUsages::COPY_DST,
                })
        };
        let simstate = buffer("simstate", samples * size);
        let word = buffer("word", samples * 16);
        self.rl.set_sim(simstate, Some(word));
    }

    fn request(&mut self, g: &[Node]) -> Result<Requested, String> {
        let r = self
            .rl
            .cache()
            .request(&stain(g), &keys(g), Tier::FULL)
            .map_err(|e| e.to_string());
        self.rl.cache().wait();
        r
    }

    /// One frame, read back.
    fn frame(&mut self) -> Vec<[u8; 4]> {
        self.rl.frame(&INPUTS, &self.view);
        let row = 256u32;
        let staging = self.h.device().create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: u64::from(row * H),
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = self.h.device().create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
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
        self.h.queue().submit([encoder.finish()]);
        let slice = staging.slice(..);
        slice.map_async(wgpu::MapMode::Read, |r| r.expect("map"));
        self.h
            .device()
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("poll");
        let bytes = slice.get_mapped_range().expect("range").to_vec();
        let mut out = Vec::new();
        for y in 0..H as usize {
            for x in 0..W as usize {
                let at = y * row as usize + x * 4;
                out.push([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
            }
        }
        out
    }
}

/// What a recovery does wrong, for a control.
#[derive(Clone, Copy, PartialEq)]
#[cfg_attr(not(feature = "controls"), allow(dead_code))]
enum Fault {
    None,
    /// The node is turned back on after the recovery, as one that left it running would be.
    LeavesNodeOn,
    /// The compile count is read after the new request, as if the dead device's pipelines had served it.
    KeepsPipelines,
}

/// While armed, opens the process's device anew if its check panics: a panic between the loss and the reopening would
/// otherwise leave the binary's later tests the destroyed device, each failing and hiding the first failure.
struct ReopenAfterPanic(bool);

impl Drop for ReopenAfterPanic {
    fn drop(&mut self) {
        if self.0 && std::thread::panicking() {
            let _ = GpuHarness::reopen();
        }
    }
}

fn check_lost_gpu(fault: Fault) {
    // It loses the process's one device, so no other test may be using it meanwhile.
    let _alone = DEVICE.write().unwrap_or_else(PoisonError::into_inner);
    // The gate's state is the process's: each arm has its own source.
    let lit = match fault {
        Fault::None => "0.6283",
        Fault::LeavesNodeOn => "0.6284",
        Fault::KeepsPipelines => "0.6285",
    };
    let text = colour(lit, "runs the GPU away");
    let g = graph(Occupant::Custom(text.clone()));
    let bare = graph(Occupant::None);
    let mut first = rig();
    // The stain without the node is compiled and cached before the loss: what a recovery must not reuse.
    first.request(&bare).expect("the bare stain");
    first.request(&g).expect("the first request");
    let before = first.frame();
    assert!(
        before
            .iter()
            .all(|p| p[0] > 150 && p[0] == p[1] && p[1] == p[2]),
        "frame one is the node's flat colour: {before:?}"
    );
    let compiles = first.rl.cache().compiles();

    let mut reopen = ReopenAfterPanic(true);
    first.h.device().destroy();
    let until = Instant::now() + Duration::from_secs(5);
    while !first.rl.cache().is_lost() && Instant::now() < until {
        let _ = first.h.device().poll(wgpu::PollType::Poll);
        std::thread::sleep(Duration::from_millis(10));
    }
    if !first.rl.cache().is_lost() {
        eprintln!(
            "the backend gave no device-lost callback: the loss is told to the cache by mark_lost"
        );
        first.rl.cache().mark_lost();
    }
    let refused = first
        .request(&g)
        .expect_err("a lost device takes no request");
    assert!(
        refused.contains("GPU was lost"),
        "a request on a lost device is refused naming the loss: {refused}"
    );
    // The process's one device is the lost one; its replacement is opened only now.
    let second = GpuHarness::reopen().expect("a new GPU device after the loss");
    reopen.0 = false;

    let recover = |rl: &mut RenderLoop| {
        rl.recover(second.device(), second.queue())
            .unwrap_or_else(|e| panic!("{e}"))
    };
    let off = recover(&mut first.rl);
    if fault == Fault::LeavesNodeOn {
        allow::turn_on(&text);
    }
    assert_eq!(off, vec![1], "exactly the custom node is turned off");
    // The loop is on the second device now: its target and sim buffers are the second's.
    let (target, view) = target(&second);
    let mut back = Rig {
        rl: first.rl,
        target,
        view,
        h: second,
    };
    back.set_sim();
    back.request(&g).expect("the request on the new device");
    let compiles = if fault == Fault::KeepsPipelines {
        back.rl.cache().compiles()
    } else {
        compiles
    };
    assert_eq!(back.rl.cache().held().len(), 1, "the node is held");
    assert_eq!(back.rl.cache().held()[0].standing, Standing::Off);
    assert_eq!(
        back.rl.cache().held()[0].note(),
        "turned off: the GPU was lost"
    );
    assert!(
        back.rl.cache().compiles() > compiles,
        "a pipeline made again on the new device, none of the dead one's reused"
    );
    let after = back.frame();
    let mut empty = rig();
    empty.request(&bare).expect("the stain whose node is empty");
    let want = empty.frame();
    assert_eq!(after, want, "the frame is the stain with that node off");
    assert_ne!(after, before, "and not the node's colour");
}

#[test]
fn other_peoples_shaders_a_lost_gpu_comes_back_with_the_node_off_and_reuses_nothing() {
    check_lost_gpu(Fault::None);
}

negative_control!(
    other_peoples_shaders_a_lost_gpu_comes_back_with_the_node_off_and_reuses_nothing,
    "a recovery that leaves the node running",
    expected = "the node is held",
    check_lost_gpu(Fault::LeavesNodeOn),
);

#[cfg(feature = "controls")]
mod other_peoples_shaders_dead_pipelines_kept {
    use super::*;

    negative_control!(
        other_peoples_shaders_a_lost_gpu_comes_back_with_the_node_off_and_reuses_nothing,
        "a recovery that keeps the dead device's pipelines",
        expected = "a pipeline made again on the new device",
        check_lost_gpu(Fault::KeepsPipelines),
    );
}
