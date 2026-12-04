//! The survey's baked variants on a GPU (`engine::variants`, `kernel::stage::survey_variants`): each compiled
//! (occupant, shadow) pair's entry against the CPU lane of the same kernel function, on the records of one quad. The GPU
//! is the harness's: lavapipe in CI; any figure here is lavapipe's, never a GPU's.
//!
//! **The criteria, fixed before the first run** (parity contract §2, §4; the survey's own, `flat_grid_gpu.rs`):
//! - mechanics: every slot of a sample to march is written by every variant, and every variant's pipeline is created
//!   through the table once;
//! - Tier N at `t = 0`: each marched sample's `E_0` and `Lz_0` within `1e-6·max(1, |x|)` of the CPU lane's;
//! - the shadow: a shadow-on variant writes a non-zero shadow word for at least one sample, and a shadow-off variant
//!   binds no shadow buffer (the table's four bindings);
//! - the shadow changes nothing of the sample, at `k_stop = 0` where nothing amplifies: for each stepper, every word of
//!   the shadow-on slot equals the shadow-off slot's but the `S` word.
//!
//! **The time budget, fixed before the run**: pipeline creation is the cost on lavapipe (about two minutes per entry
//! alone, and the grid is one 64-sample workgroup with escape, bounded and collision samples all present, so a smaller
//! grid saves nothing). Each test creates the entries it needs concurrently (`SurveyVariantPipelines::prepare`); each
//! must finish within 10 minutes on lavapipe, against 41 minutes before.
//!
//! A march is Tier S (chaos amplifies a one-ulp difference), so a grid's classes are reported here, never asserted.
//!
//! **Controls**: a shadow-on slot compared with another occupant's shadow-off slot; a GPU slot compared with the next
//! sample's CPU slot.

use std::path::Path;

use engine::contract::fast_math::FastMath;
use engine::contract::sim_config::{Horizon, SimConfig, Window};
use engine::field::latent;
use engine::first_slice::{uniforms, MarchKey, Quad};
use engine::flat_grid::{survey_uniforms, FlatGrid, Slots};
use engine::variants::{SurveyVariant, SurveyVariantPipelines};
use kernel::chart::Latent;
use kernel::driver::benettin::BenettinParams;
use kernel::payload::{sd_is_finished, sd_state, STATE_DECODE_FAILED};
use kernel::stage::survey::{load_state, record_words, state_words, store_state, SurveyUniforms};
use kernel::stage::survey_variants::{ftle_lane, shadow_words, variant_lane, FtleUniforms};
use validation::gpu::GpuHarness;
use validation::negative_control;

fn wgsl() -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    std::fs::read_to_string(root.join("target/spirv/survey.wgsl"))
        .expect("target/spirv/survey.wgsl: run `cargo xtask build-kernel` first")
}

fn bench(t: f64) -> (Slots, MarchKey) {
    let e = |k: usize| {
        let mut q = [0.0f32; 8];
        q[k] = 1.0;
        q
    };
    let quad = Quad {
        chart: Latent {
            z0: [0.180, 0.410, 0.0, -0.227, 0.0, 0.312, 0.333, 0.333].map(|x: f64| x as f32),
            q1: e(0),
            q2: e(1),
        },
        window: Window::SQUARE,
        size: [1, 1],
    };
    let sim = SimConfig {
        horizon: Horizon { t },
        ..quad.sim_key()
    };
    let key = uniforms(t).unwrap_or_else(|e| panic!("{e}"));
    let slots = FlatGrid::new(0)
        .latent_records(
            &latent(&sim),
            Window::SQUARE,
            &sim,
            key.radius,
            key.loop_values.horizon_steps,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    (slots, key)
}

fn buffer(device: &wgpu::Device, words: &[u32], usage: wgpu::BufferUsages) -> wgpu::Buffer {
    use wgpu::util::DeviceExt;
    let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: None,
        contents: &bytes,
        usage,
    })
}

fn read(h: &GpuHarness, b: &wgpu::Buffer) -> Vec<u32> {
    let readback = h.device().create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: b.size(),
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut enc = h.device().create_command_encoder(&Default::default());
    enc.copy_buffer_to_buffer(b, 0, &readback, 0, b.size());
    h.queue().submit([enc.finish()]);
    readback
        .slice(..)
        .map_async(wgpu::MapMode::Read, |r| r.expect("map"));
    h.device()
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("poll");
    let view = readback.slice(..).get_mapped_range().expect("range");
    view.as_chunks::<4>()
        .0
        .iter()
        .map(|c| u32::from_le_bytes(*c))
        .collect()
}

/// The GPU's slots and shadows after one dispatch of `variant` over `slots`.
fn gpu(
    h: &GpuHarness,
    pipes: &mut SurveyVariantPipelines,
    variant: SurveyVariant,
    slots: &Slots,
    key: &MarchKey,
    params: BenettinParams<f32>,
) -> (Vec<u32>, Vec<u32>) {
    let n = slots.len();
    let u = survey_uniforms(key, n as u32, 0);
    let rw =
        wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST;
    let uw: Vec<u32> = [u.key, u.slice].iter().flat_map(|r| r.to_array()).collect();
    let tw: Vec<u32> = key
        .loop_values
        .thresholds
        .rows
        .iter()
        .flat_map(|r| r.to_array())
        .collect();
    let (ub, tb) = (
        buffer(h.device(), &uw, wgpu::BufferUsages::UNIFORM),
        buffer(h.device(), &tw, wgpu::BufferUsages::UNIFORM),
    );
    let (rb, sb) = (
        buffer(h.device(), &slots.records, wgpu::BufferUsages::STORAGE),
        buffer(h.device(), &slots.states, rw),
    );
    let shadows = buffer(h.device(), &vec![0u32; n * shadow_words().max(1)], rw);
    let f = FtleUniforms::new(params);
    let fb = buffer(
        h.device(),
        &f.shadow.to_array(),
        wgpu::BufferUsages::UNIFORM,
    );
    let kernel = pipes
        .get(h.device(), variant)
        .unwrap_or_else(|e| panic!("{e}"));
    let bound = if variant.ftle {
        kernel.bind(h.device(), &[&[&ub, &tb, &rb, &sb, &shadows, &fb]])
    } else {
        kernel.bind(h.device(), &[&[&ub, &tb, &rb, &sb]])
    }
    .unwrap_or_else(|e| panic!("{e}"));
    let mut enc = h.device().create_command_encoder(&Default::default());
    {
        let mut pass = enc.begin_compute_pass(&Default::default());
        kernel.set(&mut pass, &bound);
        pass.dispatch_workgroups(n.div_ceil(64) as u32, 1, 1);
    }
    h.queue().submit([enc.finish()]);
    (read(h, &sb), read(h, &shadows))
}

fn params() -> BenettinParams<f32> {
    BenettinParams {
        delta_0: 1e-5,
        n_renorm: 10,
    }
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= 1e-6 * a.abs().max(1.0)
}

/// The CPU lane's slots for `variant`: the same kernel function, on the host.
fn cpu(variant: SurveyVariant, slots: &Slots, key: &MarchKey, u: &SurveyUniforms) -> Vec<u32> {
    use engine::variants::SurveyOccupant as O;
    use kernel::occupant::{kdk::Kdk, rk4::Rk4, yoshida4::Yoshida4, yoshida6::Yoshida6};
    let mut states = slots.states.clone();
    let mut shadows = vec![0u32; slots.len() * shadow_words()];
    let t = &key.loop_values.thresholds;
    let f = FtleUniforms::new(params());
    for i in 0..slots.len() as u32 {
        macro_rules! lane {
            ($a:ty) => {
                if variant.ftle {
                    ftle_lane::<$a>(i, u, t, &f, &slots.records, &mut states, &mut shadows)
                } else {
                    variant_lane::<$a>(i, u, t, &slots.records, &mut states)
                }
            };
        }
        match variant.occupant {
            O::Kdk => lane!(Kdk),
            O::Yoshida4 => lane!(Yoshida4),
            O::Yoshida6 => lane!(Yoshida6),
            O::Rk4 => lane!(Rk4),
            O::Heggie => {
                let (ic, k) =
                    kernel::stage::survey::read_record(&slots.records, i as usize * record_words());
                let at = i as usize * state_words();
                if !sd_is_finished(load_state(&states, at).packed_a) {
                    store_state(&mut states, at, &kernel::stage::survey::march(&ic, k, u, t));
                }
            }
        }
    }
    states
}

fn check_tier_n(gpu: &[u32], cpu: &[u32], slots: &Slots, shift: usize) {
    let n = slots.len();
    let mut marched = 0;
    for i in 0..n {
        let at = i * state_words();
        if sd_state(load_state(&slots.states, at).packed_a) == STATE_DECODE_FAILED {
            continue;
        }
        marched += 1;
        let (g, c) = (
            load_state(gpu, at),
            load_state(cpu, ((i + shift) % n) * state_words()),
        );
        assert!(
            g != load_state(&slots.states, at),
            "sample {i}: the slot was not written"
        );
        assert!(
            close(g.E_0, c.E_0) && close(g.Lz_0, c.Lz_0),
            "sample {i}: E_0 or Lz_0 at t = 0 off the CPU's"
        );
    }
    assert!(marched > 0, "no sample was marched");
}

#[test]
fn survey_variants_gpu() {
    let h = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
    let (slots, key) = bench(1.0);
    let u = survey_uniforms(&key, slots.len() as u32, 0);
    let mut pipes = SurveyVariantPipelines::new(wgsl(), FastMath::default());
    pipes
        .prepare(h.device(), &SurveyVariant::all())
        .unwrap_or_else(|e| panic!("{e}"));
    for v in SurveyVariant::all() {
        let (states, shadows) = gpu(&h, &mut pipes, v, &slots, &key, params());
        check_tier_n(&states, &cpu(v, &slots, &key, &u), &slots, 0);
        if v.ftle {
            assert!(
                shadows.iter().any(|&w| w != 0),
                "{v:?}: no shadow was written"
            );
        } else {
            assert_eq!(
                v.bindings(),
                4,
                "{v:?}: a shadow-off variant binds a shadow buffer"
            );
        }
    }
    assert_eq!(pipes.made().count(), SurveyVariant::all().len());
}

negative_control!(
    survey_variants_gpu,
    "a GPU slot compared with the next sample's CPU slot",
    expected = "off the CPU's",
    {
        let h = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
        let (slots, key) = bench(1.0);
        let u = survey_uniforms(&key, slots.len() as u32, 0);
        let mut pipes = SurveyVariantPipelines::new(wgsl(), FastMath::default());
        let v = SurveyVariant::all()[1];
        let (states, _) = gpu(&h, &mut pipes, v, &slots, &key, params());
        check_tier_n(&states, &cpu(v, &slots, &key, &u), &slots, 1);
    }
);

/// With no step taken (`k_stop = 0`) a shadow-on slot is the shadow-off slot's but for the `S` word.
fn check_shadow_changes_nothing(on: &[u32], off: &[u32], n: usize) {
    for i in 0..n {
        for w in 0..state_words() {
            if w != 12 {
                assert_eq!(
                    on[i * state_words() + w],
                    off[i * state_words() + w],
                    "sample {i} word {w}: the shadow changed the sample"
                );
            }
        }
    }
}

fn at_rest(slots: &Slots) -> Slots {
    let mut s = slots.clone();
    for i in 0..s.len() {
        s.records[(i + 1) * record_words() - 1] = 0;
    }
    s
}

#[test]
fn survey_variants_gpu_shadow_changes_nothing() {
    let h = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
    let (slots, key) = bench(1.0);
    let slots = at_rest(&slots);
    let mut pipes = SurveyVariantPipelines::new(wgsl(), FastMath::default());
    let pairs: Vec<(SurveyVariant, SurveyVariant)> = SurveyVariant::all()
        .into_iter()
        .filter(|v| v.ftle)
        .map(|on| {
            (
                on,
                SurveyVariant::new(on.occupant, false).expect("compiled"),
            )
        })
        .collect();
    let wanted: Vec<SurveyVariant> = pairs.iter().flat_map(|&(on, off)| [on, off]).collect();
    pipes
        .prepare(h.device(), &wanted)
        .unwrap_or_else(|e| panic!("{e}"));
    for (o, off) in pairs {
        let (a, _) = gpu(&h, &mut pipes, o, &slots, &key, params());
        let (b, _) = gpu(&h, &mut pipes, off, &slots, &key, params());
        check_shadow_changes_nothing(&a, &b, slots.len());
    }
}

negative_control!(
    survey_variants_gpu_shadow_changes_nothing,
    "a shadow-on slot compared with another occupant's shadow-off slot",
    expected = "the shadow changed the sample",
    {
        let h = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
        let (slots, key) = bench(1.0);
        // One macro-step, so two occupants' states differ.
        let mut one = slots.clone();
        for i in 0..one.len() {
            one.records[(i + 1) * record_words() - 1] = 1;
        }
        let mut pipes = SurveyVariantPipelines::new(wgsl(), FastMath::default());
        let all = SurveyVariant::all();
        let on = *all.iter().find(|v| v.ftle).expect("a shadow-on variant");
        let off = *all
            .iter()
            .find(|v| {
                !v.ftle
                    && v.occupant != on.occupant
                    && v.occupant != engine::variants::SurveyOccupant::Heggie
            })
            .expect("another occupant");
        pipes
            .prepare(h.device(), &[on, off])
            .unwrap_or_else(|e| panic!("{e}"));
        let (a, _) = gpu(&h, &mut pipes, on, &one, &key, params());
        let (b, _) = gpu(&h, &mut pipes, off, &one, &key, params());
        check_shadow_changes_nothing(&a, &b, one.len());
    }
);
