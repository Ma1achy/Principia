//! A field's outcome picture computed on this machine's GPU: every sample decoded on the CPU exactly as the app's field
//! decodes it, marched by the survey kernel on the GPU (`engine::flat_grid::Survey`, chunked at
//! `engine::field::CHUNK_SUBSTEPS`), its outcome read back and coloured with the live field's outcome palette
//! (`engine::field::Field::rgba8`). A Mac/GPU tool: run it on the owner's Mac (Metal); on lavapipe it is lavapipe's
//! picture and takes hours.
//!
//! `gpu_field_render VIEW [N] [OUTDIR] [T]` writes `<view>_gpu_<N>.png` and `<view>_gpu_<N>.txt` (the outcome histogram)
//! into `OUTDIR` (default `target/gpu-shots`). `VIEW` is `latent` (the app's capture view: the latent chart
//! `z_α × z_β` over its default window, untilted, `z₀` and every slice offset 0, horizon 50), `free_fall` (the
//! free-fall preset, `engine::outcome_presets::Preset::FreeFall`) or `all`. `N` (default 1024) is a power of two of
//! at least 8. A fourth argument `T` replaces the view's horizon, and the files then carry it: `<view>_t<T>_gpu_<N>.png`.
//!
//! `gpu_field_render VIEW check [OUTDIR] [T]` is the cross-check at 128 × 128: the GPU's outcome per sample against
//! `engine::field::Cpu`'s for the same view, and against the survey's own march run on the CPU
//! (`kernel::stage::survey::march`) on the very records the GPU reads, which tells a GPU arithmetic difference from a
//! difference between the field's march and the survey's, and it marches the ten samples slowest on the CPU as one quad
//! on the GPU first. It writes `<view>_check_128.txt` and both pictures. A measurement: it reports and never fails.
//!
//! `gpu_field_render probe T K_STOP whole|chunked|chunk:W` marches one quad of figure-eights under the horizon `T` to
//! macro-step `K_STOP` and times it against the CPU: by the one long dispatch, the chunked march, or the chunked march
//! at `W` substeps a round with lane 0's slot and carried state printed between rounds.
//!
//! `gpu_field_render frames VIEW N SPAN W,W,... [entries|tiles]` marches one `N × N` tile of `VIEW` (`latent`,
//! `free_fall` or `eight`, every sample the figure-eight) from `t = 0` as frames, one chunk round each, for each work
//! bound `W` ([`frames`]). `PRIN_DT_MACRO=dt` replaces the macro-step the loop walks. The two experiments march every
//! record to macro-step `SPAN` and time it as one frame: `entries`, the plain `survey` entry (`Survey::run`, one
//! dispatch) against `survey_chunk` with no work bound; `tiles`, the tile as `(N/64)²` sequential 64 × 64 dispatches
//! against one `N × N` dispatch, both by `survey_chunk` with no work bound.
//!
//! `PRIN_FAST_MATH=on` compiles the survey with fast-math on, which the app never does; the files then carry
//! `_fastmath_on`. `PRIN_K_STOP=K` stops every record at macro-step `K`, short of the horizon; the files then carry
//! `_kK`, and only the survey's CPU march is a like-for-like comparison.
//!
//! **Where the samples go.** The GPU decodes nothing and its samples are independent, so the flat grid's quads are only
//! a slot count here: field sample `i` (row by row from the bottom left, `engine::field::Field`'s order) is slot `i`,
//! in tiles of [`TILE`] consecutive samples, each a survey of its own. Don't march a 1024 × 1024 field as one survey:
//! its `SimState` buffer is 128 MiB, wgpu's default storage-binding limit, and the chunked march reads the whole
//! buffer back after every round.

use std::path::{Path, PathBuf};
use std::time::Instant;

use engine::contract::fast_math::FastMath;
use engine::contract::sim_config::{Horizon, Integrator, SimConfig, Window};
use engine::field::{Cpu, Field, FieldBackend, Marcher, Outcome, CHUNK_SUBSTEPS};
use engine::first_slice::{narrow, uniforms_for, MarchKey, Quad};
use engine::flat_grid::{
    plan, survey_uniforms, FlatGrid, Slots, Step, Survey, SurveyPipelines, QUAD_TEXELS,
};
use engine::outcome_presets::Preset;
use kernel::chart::Latent;
use kernel::payload::{
    sd_detail, sd_is_finished, sd_state, STATE_BOUNDED, STATE_COLLISION, STATE_DECODE_FAILED,
    STATE_ESCAPE, STATE_RUNNING, STATE_SIM_FAILED,
};
use kernel::stage::survey::{load_state, march, read_record, record_words, state_words};
use validation::gpu::GpuHarness;

/// Samples per survey: `64 · 4⁵`, the flat grid at depth 5.
const TILE: usize = 1 << 16;

/// The cross-check's size, across and up.
const CHECK_N: usize = 128;

/// The cross-check's line, fixed before any run: more than this fraction of samples in a different outcome class from
/// the CPU field's means the example's decode or readback is wrong, not the march, which chaos moves only near a
/// basin's edge. A measurement: the line is reported against, never failed on.
const GROSS_MISMATCH: f64 = 0.05;

/// The app's capture view at its horizon of 50 (`gui::real::capture_view`, rebuilt here: the engine cannot depend on
/// the GUI).
fn zero_view() -> SimConfig {
    let e = |k: usize| core::array::from_fn(|i| if i == k { 1.0f32 } else { 0.0 });
    let quad = Quad {
        chart: Latent {
            z0: [0.0; 8],
            q1: e(0),
            q2: e(1),
        },
        window: Window::SQUARE,
        size: [1, 1],
    };
    SimConfig {
        horizon: Horizon { t: 50.0 },
        ..quad.sim_key()
    }
}

fn view(name: &str) -> SimConfig {
    match name {
        "latent" => zero_view(),
        "free_fall" => Preset::FreeFall.sim(),
        _ => panic!("unknown view {name}: latent, free_fall or all"),
    }
}

/// The fast-math setting the survey compiles under: the app's default, off, unless `PRIN_FAST_MATH=on`.
fn fast_math() -> FastMath {
    match std::env::var("PRIN_FAST_MATH").as_deref() {
        Ok("on") => FastMath::On,
        _ => FastMath::default(),
    }
}

/// The macro-step every record stops at where `PRIN_K_STOP` names one below the horizon's: a march cut short, for the
/// pipeline's readback and pictures alone. The CPU field still marches to the horizon, so only the survey's CPU march is
/// its comparison.
fn k_stop_cap() -> Option<u32> {
    std::env::var("PRIN_K_STOP")
        .ok()
        .map(|k| k.parse().expect("PRIN_K_STOP: a macro-step"))
}

/// The device, its survey pipelines (shared by every tile, so each entry compiles once) and its adapter line.
struct Gpu {
    h: GpuHarness,
    pipelines: SurveyPipelines,
}

impl Gpu {
    fn open() -> Gpu {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let wgsl = std::fs::read_to_string(root.join("target/spirv/survey.wgsl"))
            .expect("target/spirv/survey.wgsl: run `cargo xtask build-kernel` first");
        let h = GpuHarness::new().expect("a GPU device");
        println!("{}; fast-math {:?}", h.adapter_info(), fast_math());
        println!(
            "max_storage_buffer_binding_size {} bytes",
            h.device().limits().max_storage_buffer_binding_size
        );
        let pipelines = SurveyPipelines::new(
            h.device(),
            &wgsl,
            engine::variants::ModuleLoader::from_dir(root.join("target/spirv")),
            fast_math(),
        )
        .expect("the survey pipelines");
        assert!(
            pipelines.chunked(),
            "the kernel's survey module has no chunked entry"
        );
        let gpu = Gpu { h, pipelines };
        // One quad stopped at 0 macro-steps: the entries' compile and a dispatch with no step taken, timed apart from
        // any march.
        let t = Instant::now();
        let key = engine::first_slice::uniforms(1.0).expect("a march key");
        let eight = narrow(&validation::drift::figure_eight().ic);
        let mut slots = Slots::with_capacity(64);
        for _ in 0..64 {
            slots.push(&eight, None, key.radius, 0);
        }
        march_gpu(&gpu, &key, &slots, "warm-up", false);
        println!(
            "warm-up (compile, no step): {:.1} s",
            t.elapsed().as_secs_f64()
        );
        gpu
    }
}

/// One quad of figure-eights under the horizon `t`, stopped at `k_stop`, timed against the survey's march on the CPU.
/// `how` is `whole` (the one long dispatch), `chunked` (the chunked march at [`CHUNK_SUBSTEPS`]) or `chunk:W` (the
/// chunked march at `W` substeps a round, lane 0's slot and carried state printed after the first rounds and from round 120, stopped after 130).
fn probe(gpu: &Gpu, t: f64, k_stop: u32, how: &str) {
    let key = engine::first_slice::uniforms(t).expect("a march key");
    let eight = narrow(&validation::drift::figure_eight().ic);
    let (device, queue) = (gpu.h.device(), gpu.h.queue());
    let mut slots = Slots::with_capacity(64);
    for _ in 0..64 {
        slots.push(&eight, None, key.radius, k_stop);
    }
    let start = Instant::now();
    let cpu = march_survey_cpu(&key, &slots);
    let cpu_s = start.elapsed().as_secs_f64();
    println!(
        "probe T {t} ({} macro-steps), k_stop {k_stop}: CPU {cpu_s:.3} s ({})",
        key.loop_values.horizon_steps,
        class(cpu[0].0)
    );
    let start = Instant::now();
    let lane0 = |states: &[u32]| {
        format!(
            "{}, t_end_step {}",
            class(outcome_at(states, 0)),
            kernel::payload::tm_t_end_step(load_state(states, 0).times)
        )
    };
    let gpu_class = match how {
        "chunked" => class(march_gpu(gpu, &key, &slots, "probe", true)[0]),
        "whole" => {
            let survey =
                Survey::new(device, &FlatGrid::new(0), &key, 0, &slots, false).expect("the survey");
            survey
                .run(device, queue, &gpu.pipelines)
                .expect("the one dispatch");
            lane0(&survey.states(device, queue).expect("the readback"))
        }
        _ => {
            let work: u32 = how
                .strip_prefix("chunk:")
                .and_then(|w| w.parse().ok())
                .expect("whole, chunked or chunk:W");
            let mut survey =
                Survey::new(device, &FlatGrid::new(0), &key, 0, &slots, false).expect("the survey");
            survey
                .enable_chunking(device, work)
                .expect("the chunked march");
            let survey = survey;
            survey
                .run_chunked(device, queue, &gpu.pipelines, |round| {
                    let states = survey.states(device, queue).expect("the readback");
                    let carried = survey
                        .carried(device, queue)
                        .expect("the carried readback")
                        .expect("chunking is on");
                    let c = kernel::stage::survey::load_carried(&carried, 0);
                    if round <= 3 || round >= 120 {
                        println!(
                        "probe round {round} at {:.3} s: {}, carried steps {}, registered {}, re-registrations {}",
                        start.elapsed().as_secs_f64(),
                        lane0(&states),
                        c.steps,
                        c.registered,
                        c.re_registrations
                    );
                    }
                    round < 130
                })
                .expect("the march");
            lane0(&survey.states(device, queue).expect("the readback"))
        }
    };
    println!(
        "probe T {t}, k_stop {k_stop}, {how}: GPU {:.3} s ({gpu_class})",
        start.elapsed().as_secs_f64()
    );
}

/// Every sample's record and first slot, `n × n` in the field's order, decoded by the field's own [`Marcher`] (its
/// chart, window, repetition and decode) and narrowed once, as [`Marcher::begin`] narrows it.
fn records(sim: &SimConfig, n: usize, key: &MarchKey) -> Slots {
    let marcher = Marcher::new(sim, [n, n], false).expect("the field's marcher");
    let pool = engine::pool::shared().expect("the CPU pool");
    let decoded = pool
        .map(n * n, |i| {
            marcher.decoded(i).map(|d| (narrow(&d.ic), d.degenerate))
        })
        .expect("every sample's decode");
    let mut slots = Slots::with_capacity(n * n);
    for (ic, degenerate) in &decoded {
        let k_stop = k_stop_cap().map_or(key.loop_values.horizon_steps, |k| {
            k.min(key.loop_values.horizon_steps)
        });
        slots.push(ic, *degenerate, key.radius, k_stop);
    }
    slots
}

/// The outcome in the slot at word `at` of `states`.
fn outcome_at(states: &[u32], at: usize) -> Outcome {
    let s = load_state(states, at);
    Outcome {
        state: sd_state(s.packed_a),
        detail: sd_detail(s.packed_a),
    }
}

/// `slots` marched on the GPU, tile by tile, chunked: each sample's outcome, in slot order. A count below [`TILE`] is
/// one tile, and must be a flat grid's, `64 · 4^d`.
fn march_gpu(gpu: &Gpu, key: &MarchKey, slots: &Slots, label: &str, report: bool) -> Vec<Outcome> {
    let total = slots.len();
    let tile = total.min(TILE);
    assert!(
        total.is_multiple_of(tile),
        "{total} samples in tiles of {tile}"
    );
    let depth = ((tile / 64).trailing_zeros() / 2) as usize;
    let grid = FlatGrid::new(depth as u32);
    assert_eq!(grid.samples(), tile, "a tile is not a flat grid");
    let (rw, sw) = (record_words(), state_words());
    let start = Instant::now();
    let mut out = Vec::with_capacity(total);
    for t in 0..total / tile {
        let part = Slots {
            records: slots.records[t * tile * rw..(t + 1) * tile * rw].to_vec(),
            states: slots.states[t * tile * sw..(t + 1) * tile * sw].to_vec(),
        };
        let (device, queue) = (gpu.h.device(), gpu.h.queue());
        if report {
            println!(
                "{label}: dispatching tile {} of {} at {:.1} s",
                t + 1,
                total / tile,
                start.elapsed().as_secs_f64()
            );
        }
        let mut survey = Survey::new(device, &grid, key, 0, &part, false).expect("the survey");
        survey
            .enable_chunking(device, CHUNK_SUBSTEPS)
            .expect("the chunked march");
        let rounds = survey
            .run_chunked(device, queue, &gpu.pipelines, |round| {
                if report && (round <= 8 || round.is_power_of_two()) {
                    println!(
                        "{label}: tile {}, round {round} at {:.1} s",
                        t + 1,
                        start.elapsed().as_secs_f64()
                    );
                }
                true
            })
            .expect("the march");
        let states = survey.states(device, queue).expect("the slots' readback");
        out.extend((0..tile).map(|j| outcome_at(&states, j * sw)));
        if !report {
            continue;
        }
        println!(
            "{label}: tile {} of {}, {rounds} rounds, at {:.1} s",
            t + 1,
            total / tile,
            start.elapsed().as_secs_f64()
        );
    }
    out
}

/// The same records marched on the CPU by the survey's own kernel function at f32, the slots the host wrote finished
/// (a decode failure) kept as written: what the GPU computes, but for its arithmetic and shader compiler. Each
/// sample's outcome, and its march's wall time in ms.
fn march_survey_cpu(key: &MarchKey, slots: &Slots) -> Vec<(Outcome, f64)> {
    let u = survey_uniforms(key, slots.len() as u32, 0).expect("the survey's uniform");
    let pool = engine::pool::shared().expect("the CPU pool");
    pool.map(slots.len(), |i| -> Result<(Outcome, f64), ()> {
        let at = i * state_words();
        if sd_is_finished(load_state(&slots.states, at).packed_a) {
            return Ok((outcome_at(&slots.states, at), 0.0));
        }
        let (ic, k_stop) = read_record(&slots.records, i * record_words());
        let t = Instant::now();
        let s = march(&ic, k_stop, &u, &key.loop_values.thresholds);
        let ms = t.elapsed().as_secs_f64() * 1e3;
        Ok((
            Outcome {
                state: sd_state(s.packed_a),
                detail: sd_detail(s.packed_a),
            },
            ms,
        ))
    })
    .expect("the CPU survey march")
}

/// The slots `picked` of `slots`, each once, then repeated in turn to a flat grid's 64.
fn pick(slots: &Slots, picked: &[usize]) -> Slots {
    let (rw, sw) = (record_words(), state_words());
    let mut out = Slots::with_capacity(64);
    for k in 0..64 {
        let i = picked[k % picked.len()];
        out.records
            .extend_from_slice(&slots.records[i * rw..(i + 1) * rw]);
        out.states
            .extend_from_slice(&slots.states[i * sw..(i + 1) * sw]);
    }
    out
}

fn state_name(state: u32) -> &'static str {
    match state {
        STATE_ESCAPE => "escape",
        STATE_BOUNDED => "bounded",
        STATE_COLLISION => "collision",
        STATE_RUNNING => "running",
        STATE_SIM_FAILED => "sim_failed",
        STATE_DECODE_FAILED => "decode_failed",
        _ => "unknown",
    }
}

fn class(o: Outcome) -> String {
    format!("{} {}", state_name(o.state), o.detail)
}

fn write_png(path: &Path, field: &Field) {
    let [w, h] = field.size;
    let file = std::fs::File::create(path).expect("the PNG");
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w as u32, h as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_compression(png::Compression::High);
    enc.write_header()
        .expect("the PNG's header")
        .write_image_data(&field.rgba8())
        .expect("the PNG's rows");
    println!("wrote {}", path.display());
}

fn histogram(field: &Field) -> String {
    let mut text = String::from("# state detail samples fraction\n");
    let total = field.outcomes.len();
    for (o, count) in field.histogram() {
        text += &format!(
            "{} {} {count} {:.4}\n",
            state_name(o.state),
            o.detail,
            count as f64 / total as f64
        );
    }
    text + &format!("total {total}\n")
}

/// The march key the GPU marches `sim` under, and the guard that the survey marches what the field does.
fn key_of(sim: &SimConfig) -> MarchKey {
    assert_eq!(
        sim.integrator,
        Integrator::default(),
        "the chunked survey marches the default pair only"
    );
    uniforms_for(sim).expect("the sim key's march key")
}

/// A view to compute: its name, its sim key, and the name its files take, which carries the horizon where it was set.
struct View {
    name: String,
    sim: SimConfig,
    file: String,
}

impl View {
    fn of(name: &str, horizon: Option<f64>) -> View {
        let mut sim = view(name);
        let file = match horizon {
            Some(t) => {
                sim.horizon.t = t;
                format!("{name}_t{t}")
            }
            None => name.to_owned(),
        };
        let file = match k_stop_cap() {
            Some(k) => format!("{file}_k{k}"),
            None => file,
        };
        let file = if fast_math() == FastMath::On {
            format!("{file}_fastmath_on")
        } else {
            file
        };
        View {
            name: name.to_owned(),
            sim,
            file,
        }
    }
}

/// The march key's values, printed before a march.
fn describe(key: &MarchKey, sim: &SimConfig) -> String {
    let l = &key.loop_values;
    format!(
        "horizon {}, dt_macro {}, {} macro-steps, N_max {}, stop on escape {}, chunk {CHUNK_SUBSTEPS} substeps",
        sim.horizon.t, l.dt_macro, l.horizon_steps, l.n_max, key.stop_on_escape
    )
}

fn render(gpu: &Gpu, v: &View, n: usize, out: &Path) {
    let (name, file) = (&v.name, &v.file);
    let key = key_of(&v.sim);
    println!("{name} {n} x {n}: {}", describe(&key, &v.sim));
    let start = Instant::now();
    let slots = records(&v.sim, n, &key);
    let decoded = start.elapsed().as_secs_f64();
    let outcomes = march_gpu(gpu, &key, &slots, name, true);
    let wall = start.elapsed().as_secs_f64();
    let field = Field {
        size: [n, n],
        outcomes,
    };
    println!(
        "{name} {n} x {n}: decode {decoded:.1} s, GPU march {:.1} s, wall {wall:.1} s",
        wall - decoded
    );
    write_png(&out.join(format!("{file}_gpu_{n}.png")), &field);
    let text = format!(
        "# {name} view, {n} x {n} samples, marched on the GPU ({}); {}; wall {wall:.1} s (decode {decoded:.1} s).\n\
         # To regenerate: cargo run --release -p engine --example gpu_field_render -- {name} {n}\n{}",
        gpu.h.adapter_info(),
        describe(&key, &v.sim),
        histogram(&field)
    );
    let path = out.join(format!("{file}_gpu_{n}.txt"));
    std::fs::write(&path, &text).expect("the histogram");
    print!("{text}");
}

/// A pair of classes, one per arm, and how many samples are in it.
type Pairs = Vec<((Outcome, Outcome), usize)>;

/// The samples of `a` and `b` in different classes, and how many of each `(a, b)` pair, the most common first.
fn differing(a: &[Outcome], b: &[Outcome]) -> (usize, Pairs) {
    let mut pairs = std::collections::BTreeMap::new();
    for (x, y) in a.iter().zip(b) {
        if x != y {
            *pairs.entry((*x, *y)).or_insert(0usize) += 1;
        }
    }
    let mut pairs: Pairs = pairs.into_iter().collect();
    pairs.sort_by_key(|p| std::cmp::Reverse(p.1));
    (pairs.iter().map(|p| p.1).sum(), pairs)
}

fn compare(text: &mut String, label: &str, names: [&str; 2], a: &[Outcome], b: &[Outcome]) {
    let (count, pairs) = differing(a, b);
    let fraction = count as f64 / a.len() as f64;
    let verdict = if fraction > GROSS_MISMATCH {
        "OVER"
    } else {
        "within"
    };
    *text += &format!(
        "{label}: {count} of {} samples in a different class, {:.4} ({verdict} the {GROSS_MISMATCH} gross-mismatch line)\n",
        a.len(),
        fraction
    );
    *text += &format!("  {:<18} {:<18} samples\n", names[0], names[1]);
    for ((x, y), k) in pairs {
        *text += &format!("  {:<18} {:<18} {k}\n", class(x), class(y));
    }
}

fn check(gpu: &Gpu, v: &View, out: &Path) {
    let n = CHECK_N;
    let (name, file) = (&v.name, &v.file);
    let key = key_of(&v.sim);
    let report = out.join(format!("{file}_check_{n}.txt"));
    let mut text = format!(
        "# {name} view, {n} x {n}: the GPU's outcome per sample against the CPU's. {}\n# {}\n",
        gpu.h.adapter_info(),
        describe(&key, &v.sim)
    );
    print!("{text}");
    let slots = records(&v.sim, n, &key);
    // The CPU arms first, so a GPU march that does not return still leaves them in the report.
    let t = Instant::now();
    let cpu = Cpu.field(&v.sim, [n, n]).expect("the CPU field");
    let cpu_s = t.elapsed().as_secs_f64();
    let t = Instant::now();
    let timed = march_survey_cpu(&key, &slots);
    let survey_s = t.elapsed().as_secs_f64();
    let survey_cpu: Vec<Outcome> = timed.iter().map(|p| p.0).collect();
    let mut slowest: Vec<usize> = (0..timed.len()).collect();
    slowest.sort_by(|&a, &b| timed[b].1.total_cmp(&timed[a].1));
    slowest.truncate(10);
    let total_ms: f64 = timed.iter().map(|p| p.1).sum();
    text += &format!(
        "CPU field {cpu_s:.1} s; survey march on the CPU {survey_s:.1} s wall, {:.1} s summed over samples, mean {:.3} ms\n\
         the survey march's ten slowest samples on the CPU (index, ms, outcome):\n",
        total_ms / 1e3,
        total_ms / timed.len() as f64
    );
    for &i in &slowest {
        text += &format!("  {i} {:.1} {}\n", timed[i].1, class(timed[i].0));
    }
    compare(
        &mut text,
        "CPU survey march vs CPU field",
        ["CPU field", "CPU survey"],
        &cpu.outcomes,
        &survey_cpu,
    );
    std::fs::write(&report, &text).expect("the report");
    print!("{text}");
    // The slowest samples alone, one quad: what a round costs where the CPU's march is longest.
    let t = Instant::now();
    let slow = march_gpu(gpu, &key, &pick(&slots, &slowest), "slowest", true);
    text += &format!(
        "the ten slowest samples, one quad on the GPU: {:.1} s; GPU classes {}\n",
        t.elapsed().as_secs_f64(),
        slow[..slowest.len()]
            .iter()
            .map(|&o| class(o))
            .collect::<Vec<_>>()
            .join(", ")
    );
    std::fs::write(&report, &text).expect("the report");
    let t = Instant::now();
    let gpu_field = Field {
        size: [n, n],
        outcomes: march_gpu(gpu, &key, &slots, name, true),
    };
    text += &format!("GPU march {:.1} s\n", t.elapsed().as_secs_f64());
    compare(
        &mut text,
        "GPU survey vs CPU field (engine::field::Cpu)",
        ["CPU field", "GPU"],
        &cpu.outcomes,
        &gpu_field.outcomes,
    );
    compare(
        &mut text,
        "GPU survey vs the survey's march on the CPU, same records",
        ["CPU survey", "GPU"],
        &survey_cpu,
        &gpu_field.outcomes,
    );
    text += &format!("# GPU histogram\n{}", histogram(&gpu_field));
    text += &format!("# CPU field histogram\n{}", histogram(&cpu));
    std::fs::write(&report, &text).expect("the report");
    print!("{text}");
    write_png(&out.join(format!("{file}_gpu_{n}.png")), &gpu_field);
    write_png(&out.join(format!("{file}_cpu_{n}.png")), &cpu);
}

/// The march as frames: one `n × n` tile of `view` from `t = 0`, chunked at `W` substeps a round for each `W` in
/// `bounds`, each round a frame, for at most `span / W` rounds. The regularised pair only integrates between sync
/// boundaries (every `Δ_sync` of simulation time, 125 macro-steps at dt 0.001), and a thread ends its chunk at the first
/// boundary past `W` substeps, so a `W` below one interval's substeps is one sync interval a frame, the shortest frame
/// the chunked march has. A frame's wall time is the round's: the submission, the wait, the slots' readback and the
/// settled check; the readback alone is timed apart, after the march. At `n ≤ 64` the same records are then marched
/// to the horizon on the CPU by the survey's own kernel function, every core, for a like-for-like rate.
fn frames(gpu: &Gpu, view: &str, n: usize, span: u32, bounds: &[u32]) {
    let (key, slots) = frame_records(view, n, None);
    frames_rounds(gpu, view, n, span, bounds, &key, &slots);
}

/// The march key and records of `view` at `n × n`, every record stopped at `k_stop` where given.
fn frame_records(view: &str, n: usize, k_stop: Option<u32>) -> (MarchKey, Slots) {
    // `eight`: every sample the figure-eight, so every lane of a SIMD group takes the same path; against the field's
    // own samples it separates divergence from the per-thread cost.
    let (key, slots) = if view == "eight" {
        let key = engine::first_slice::uniforms(50.0).expect("a march key");
        let eight = narrow(&validation::drift::figure_eight().ic);
        let mut slots = Slots::with_capacity(n * n);
        for _ in 0..n * n {
            slots.push(&eight, None, key.radius, key.loop_values.horizon_steps);
        }
        (key, slots)
    } else {
        let v = View::of(view, None);
        let mut key = key_of(&v.sim);
        // `PRIN_DT_MACRO`: the macro-step the loop walks. At Δ_sync (1/8) the default pair integrates exactly as at
        // 0.001, with one pass per interval and no idle pass between boundaries.
        if let Ok(dt) = std::env::var("PRIN_DT_MACRO") {
            key = engine::first_slice::march_key(&engine::contract::sim_uniforms::SimUniforms {
                t_horizon: v.sim.horizon.t,
                dt_macro: dt.parse().expect("PRIN_DT_MACRO: a step"),
                stop_on_escape: v.sim.escape.stop_on_escape,
                ..Default::default()
            })
            .expect("the march key");
        }
        let slots = records(&v.sim, n, &key);
        (key, slots)
    };
    let slots = match k_stop {
        Some(k) => stopped_at(&slots, k),
        None => slots,
    };
    (key, slots)
}

/// `slots` with every record's stop index at most `k`.
fn stopped_at(slots: &Slots, k: u32) -> Slots {
    let rw = record_words();
    let mut out = Slots {
        records: slots.records.clone(),
        states: slots.states.clone(),
    };
    for i in 0..slots.len() {
        let at = i * rw + rw - 1;
        out.records[at] = out.records[at].min(k);
    }
    out
}

fn frames_rounds(
    gpu: &Gpu,
    view: &str,
    n: usize,
    span: u32,
    bounds: &[u32],
    key: &MarchKey,
    slots: &Slots,
) {
    let depth = (n * n / 64).trailing_zeros() / 2;
    let grid = FlatGrid::new(depth);
    assert_eq!(grid.samples(), n * n, "{n} x {n} is not a flat grid");
    let (device, queue) = (gpu.h.device(), gpu.h.queue());
    println!(
        "frames: {view} {n} x {n} ({} samples), first {span} macro-steps (dt {}), {}",
        n * n,
        key.loop_values.dt_macro,
        gpu.h.adapter_info()
    );
    println!("W  frames  median_ms  p10_ms  p90_ms  total_s  readback_ms  running_after");
    for &w in bounds {
        let rounds = (span / w).max(1);
        let mut survey = Survey::new(device, &grid, key, 0, slots, false).expect("the survey");
        survey
            .enable_chunking(device, w)
            .expect("the chunked march");
        let mut marks = vec![Instant::now()];
        let start = Instant::now();
        survey
            .run_chunked(device, queue, &gpu.pipelines, |round| {
                marks.push(Instant::now());
                round < rounds
            })
            .expect("the march");
        let total = marks.last().unwrap().duration_since(start).as_secs_f64();
        let mut ms: Vec<f64> = marks
            .windows(2)
            .map(|p| p[1].duration_since(p[0]).as_secs_f64() * 1e3)
            .collect();
        ms.sort_by(f64::total_cmp);
        let q = |f: f64| ms[((ms.len() - 1) as f64 * f).round() as usize];
        let t = Instant::now();
        let mut states = Vec::new();
        for _ in 0..10 {
            states = survey.states(device, queue).expect("the readback");
        }
        let readback = t.elapsed().as_secs_f64() * 1e2;
        let sw = state_words();
        let running = (0..n * n)
            .filter(|&j| !sd_is_finished(load_state(&states, j * sw).packed_a))
            .count();
        let mut classes = std::collections::BTreeMap::new();
        for j in 0..n * n {
            let o = outcome_at(&states, j * sw);
            *classes
                .entry((state_name(o.state), o.detail))
                .or_insert(0u32) += 1;
        }
        let digest = (0..n * n).fold(0u64, |h, j| {
            let o = outcome_at(&states, j * sw);
            h.wrapping_mul(1_000_003)
                .wrapping_add(u64::from(o.state) << 8 | u64::from(o.detail))
        });
        println!("classes {classes:?} outcome digest {digest:016x}");
        println!(
            "{w}  {}  {:.2}  {:.2}  {:.2}  {total:.2}  {readback:.2}  {running}",
            ms.len(),
            q(0.5),
            q(0.1),
            q(0.9)
        );
    }
    if n <= 64 {
        let t = Instant::now();
        march_survey_cpu(key, slots);
        println!(
            "CPU survey march, {} samples to the horizon, every core: {:.2} s",
            n * n,
            t.elapsed().as_secs_f64()
        );
    }
}

/// A survey of `slots`, a flat grid's count, with the chunked march enabled at no work bound where `chunk`.
fn survey_of(gpu: &Gpu, key: &MarchKey, slots: &Slots, chunk: bool) -> Survey {
    let depth = (slots.len() / 64).trailing_zeros() / 2;
    let grid = FlatGrid::new(depth);
    assert_eq!(
        grid.samples(),
        slots.len(),
        "{} samples is not a flat grid",
        slots.len()
    );
    let mut survey = Survey::new(gpu.h.device(), &grid, key, 0, slots, false).expect("the survey");
    if chunk {
        survey
            .enable_chunking(gpu.h.device(), u32::MAX)
            .expect("the chunked march");
    }
    survey
}

/// `survey` marched to every record's stop as one frame, from the submission to the slots read back once: by
/// `survey_chunk` in one round where `chunk`, else by the plain `survey` entry. Both arms time the same work, the
/// survey dispatch, its wait and one slot readback; neither times the resolve pass (the plain arm doesn't dispatch it,
/// the chunked arm's runs after the clock stops). The wall time in seconds and the slots.
fn one_frame(gpu: &Gpu, survey: &Survey, quads: u32, chunk: bool) -> (f64, Vec<u32>) {
    let (device, queue) = (gpu.h.device(), gpu.h.queue());
    let start = Instant::now();
    if chunk {
        // The round's own wait and readback end the frame; the resolve pass after it is not timed.
        let mut end = None;
        survey
            .run_chunked(device, queue, &gpu.pipelines, |_| {
                end = Some(start.elapsed().as_secs_f64());
                false
            })
            .expect("the chunked march");
        let states = survey.states(device, queue).expect("the readback");
        (end.expect("one round"), states)
    } else {
        let march: Vec<Step> = plan(quads, 0)
            .into_iter()
            .filter(|s| matches!(s, Step::Survey { .. }))
            .collect();
        survey
            .run_steps(device, queue, &gpu.pipelines, &march)
            .expect("the one dispatch");
        let states = survey.states(device, queue).expect("the readback");
        (start.elapsed().as_secs_f64(), states)
    }
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

/// The plain `survey` entry against `survey_chunk` with no work bound, every record stopped at `span`: three frames
/// each, alternating, and whether the two leave the same slots, word for word.
fn entries(gpu: &Gpu, view: &str, n: usize, span: u32) {
    let (key, slots) = frame_records(view, n, Some(span));
    let quads = (n * n) as u32 / QUAD_TEXELS;
    println!(
        "entries: {view} {n} x {n}, to macro-step {span} (dt {}), {}",
        key.loop_values.dt_macro,
        gpu.h.adapter_info()
    );
    // The plain entry's pipeline compiled before any timing; `Gpu::open` compiled the chunked one.
    let mut warm = Slots::with_capacity(64);
    let eight = narrow(&validation::drift::figure_eight().ic);
    for _ in 0..64 {
        warm.push(&eight, None, key.radius, 0);
    }
    one_frame(gpu, &survey_of(gpu, &key, &warm, false), 1, false);
    let (mut plain, mut chunk) = (Vec::new(), Vec::new());
    let (mut a, mut b) = (Vec::new(), Vec::new());
    for _ in 0..3 {
        let (t, s) = one_frame(gpu, &survey_of(gpu, &key, &slots, false), quads, false);
        plain.push(t);
        a = s;
        let (t, s) = one_frame(gpu, &survey_of(gpu, &key, &slots, true), quads, true);
        chunk.push(t);
        b = s;
    }
    println!(
        "survey (plain) s: {plain:.3?}, median {:.3}",
        median(plain.clone())
    );
    println!(
        "survey_chunk s: {chunk:.3?}, median {:.3}",
        median(chunk.clone())
    );
    println!(
        "plain / chunk: {:.3}; slots identical: {}",
        median(plain) / median(chunk),
        a == b
    );
}

/// `n × n` as `(n/64)²` sequential 64 × 64 dispatches against one `n × n` dispatch, by `survey_chunk` with no work
/// bound, every record stopped at `span`: two frames each, and whether the two leave the same slots. A 64 × 64 tile is
/// 4096 consecutive records in the field's order, so a SIMD group holds the same samples in both arms.
fn tiles(gpu: &Gpu, view: &str, n: usize, span: u32) {
    const TILE: usize = 64 * 64;
    assert!(n > 64 && (n * n).is_multiple_of(TILE), "tiles: N above 64");
    let (key, slots) = frame_records(view, n, Some(span));
    let quads = (n * n) as u32 / QUAD_TEXELS;
    println!(
        "tiles: {view} {n} x {n}, to macro-step {span} (dt {}), {}",
        key.loop_values.dt_macro,
        gpu.h.adapter_info()
    );
    let (rw, sw) = (record_words(), state_words());
    let parts: Vec<Slots> = (0..n * n / TILE)
        .map(|t| Slots {
            records: slots.records[t * TILE * rw..(t + 1) * TILE * rw].to_vec(),
            states: slots.states[t * TILE * sw..(t + 1) * TILE * sw].to_vec(),
        })
        .collect();
    let (mut whole, mut split) = (Vec::new(), Vec::new());
    let (mut a, mut b) = (Vec::new(), Vec::new());
    for _ in 0..2 {
        let (t, s) = one_frame(gpu, &survey_of(gpu, &key, &slots, true), quads, true);
        whole.push(t);
        a = s;
        let surveys: Vec<Survey> = parts
            .iter()
            .map(|p| survey_of(gpu, &key, p, true))
            .collect();
        let mut total = 0.0;
        b.clear();
        for survey in &surveys {
            let (t, s) = one_frame(gpu, survey, TILE as u32 / QUAD_TEXELS, true);
            total += t;
            b.extend(s);
        }
        split.push(total);
    }
    println!(
        "one {n} x {n} dispatch s: {whole:.3?}, median {:.3}",
        median(whole.clone())
    );
    println!(
        "{} sequential 64 x 64 dispatches s: {split:.3?}, median {:.3}",
        parts.len(),
        median(split.clone())
    );
    println!(
        "split / whole: {:.3}; slots identical: {}",
        median(split) / median(whole),
        a == b
    );
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let which = args.first().map_or("all", String::as_str);
    if which == "frames" {
        let arg = |k: usize| {
            args.get(k)
                .expect("frames VIEW N SPAN W,W,... [entries|tiles]")
        };
        let (view, n, span) = (
            arg(1),
            arg(2).parse().expect("N"),
            arg(3).parse().expect("SPAN"),
        );
        match args.get(5).map(String::as_str) {
            Some("entries") => return entries(&Gpu::open(), view, n, span),
            Some("tiles") => return tiles(&Gpu::open(), view, n, span),
            Some(other) => panic!("frames: no experiment {other}: entries or tiles"),
            None => {}
        }
        let bounds: Vec<u32> = arg(4)
            .split(',')
            .map(|w| w.parse().expect("a bound W"))
            .collect();
        frames(&Gpu::open(), view, n, span, &bounds);
        return;
    }
    if which == "probe" {
        let arg = |k: usize| args.get(k).expect("probe T K_STOP whole|chunked|chunk:W");
        probe(
            &Gpu::open(),
            arg(1).parse().expect("T"),
            arg(2).parse().expect("K_STOP"),
            arg(3),
        );
        return;
    }
    let views: Vec<&str> = match which {
        "all" => vec!["latent", "free_fall"],
        one => vec![one],
    };
    let mode = args.get(1).map_or("1024", String::as_str);
    let out = PathBuf::from(args.get(2).map_or("target/gpu-shots", String::as_str));
    let horizon: Option<f64> = args.get(3).map(|t| t.parse().expect("the horizon T"));
    std::fs::create_dir_all(&out).expect("the output directory");
    let gpu = Gpu::open();
    for name in views {
        let v = View::of(name, horizon);
        if mode == "check" {
            check(&gpu, &v, &out);
        } else {
            let n: usize = mode.parse().expect("N");
            assert!(
                n >= 8 && n.is_power_of_two(),
                "N = {n}: a power of two of at least 8"
            );
            render(&gpu, &v, n, &out);
        }
    }
}
