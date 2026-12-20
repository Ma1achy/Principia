//! What playback costs a frame once the march goes on from the previous landing, against the march from 0 at each
//! landing. A measurement: it reports and never fails on a number.
//!
//! The view is what a 1024² figure at the High tier holds, `N = 64`, `E = 3` (4 copies), `Δ_sync = 1/8`, on the app's
//! zero view (`z_α × z_β`, `z₀` at the origin), horizon 38 (304 landings). The High view refines to 16 quads a plane
//! (`REFINE_SAMPLES / N²`), 64 quad copies; this machine marches `--quads Q` of them (level-2 cells from the bottom
//! left, every copy of each) and the full view's figures are scaled by `16 / Q`.
//!
//! - **Kept** ([`CpuKept`], and with `--survey` the GPU's kept survey on the host's lanes, [`OnCpu`]): playback of 300
//!   frames, one landing a frame, every quad copy gone on to the frame's landing. A frame's integration is the wall time
//!   of its quad copies' [`Kept::to`]; its presentation here is the engine's part only, the bodies moved into a
//!   [`QuadCache`] (the GUI's resolve, stain and upload are not in it and this change leaves them as they were).
//! - **From 0** ([`Cpu::stored_at`]): the frame at landing `k` marches every quad copy from `t = 0` to `k`, as every
//!   frame does with a backend that keeps no march; `--reps R` frames at each of landings 8, 32 and 128.
//!
//! "At landing `k`" for the kept arm is the nine frames presenting landings `k − 4` to `k + 4`; their p50 is reported,
//! and the p50 over all 300 frames. Resident bytes: [`Kept::bytes`] after the last frame, per quad copy and scaled to
//! the High view's 64.
//!
//! **The checkerboard** (`--checker`, `crate::checkerboard`): the kept arm twice, mask off and on, the same 300 frames;
//! on, frame 1 lands whole and every frame after is the live set's checkered landing. Integration and presentation are
//! reported apart, each as on over off of its p50 over the 300 frames. Criteria, written before the run: the plan's
//! win, `on ≤ 0.6× off` for a frame (integration + presentation); and the plan's prediction for integration once the
//! march goes on, on over off within 0.85× to 1.15× (the held half marches two landings on its turn). Presentation here
//! is the engine's part only (the cache insert), which the mask does not touch: the GUI's resolve, stain and upload,
//! where the halving is expected, come with the colour hold.
//!
//! `cargo run --release -p engine --example kept_measure -- [--quads Q] [--reps R] [--survey] [--checker]`.

use std::time::{Duration, Instant};

use engine::checkerboard::Checker;
use engine::contract::sim_config::{Horizon, SimConfig, Window};
use engine::field::{Cancel, Cpu, CpuKept, FieldBackend, Kept};
use engine::field_service::Body;
use engine::first_slice::Quad as SliceQuad;
use engine::quadtree::cache::{QuadCache, QuadKey, Source};
use engine::quadtree::gpu::{OnCpu, SurveyField};
use engine::quadtree::{Quad, QuadAddress};
use kernel::chart::Latent;

const N: usize = 64;
const COPIES: u32 = 4;
const HORIZON: f64 = 38.0;
const FRAMES: u32 = 300;
const AT: [u32; 3] = [8, 32, 128];
/// The High view's quads a plane.
const HIGH_QUADS: usize = 16;

fn zero_view() -> SimConfig {
    let e = |k: usize| core::array::from_fn(|i| if i == k { 1.0f32 } else { 0.0 });
    let quad = SliceQuad {
        chart: Latent {
            z0: [0.0; 8],
            q1: e(0),
            q2: e(1),
        },
        window: Window::SQUARE,
        size: [1, 1],
    };
    SimConfig {
        horizon: Horizon::at(HORIZON),
        ..quad.sim_key()
    }
}

fn arg(name: &str) -> Option<usize> {
    let args: Vec<String> = std::env::args().collect();
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .and_then(|v| v.parse().ok())
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1e3
}

fn p50(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

/// The quad copies marched: `quads` level-2 cells, every copy of each, with their keys.
fn quad_copies(quads: usize) -> Vec<(SimConfig, u32, QuadKey)> {
    let anchor = zero_view();
    (0..quads)
        .flat_map(|q| {
            let quad = Quad {
                address: QuadAddress {
                    level: 2,
                    i: (q % 4) as i32,
                    j: (q / 4) as i32,
                },
                n: N,
            };
            let anchor = anchor.clone();
            (0..COPIES).map(move |copy| {
                (
                    quad.sim(&anchor),
                    copy,
                    QuadKey::of_copy(&anchor, &quad, Source::cpu(), copy),
                )
            })
        })
        .collect()
}

/// Playback of [`FRAMES`] frames through kept marches `make` makes: each frame's integration and presentation, ms, and
/// the bytes kept after the last.
fn kept_arm(
    name: &str,
    jobs: &[(SimConfig, u32, QuadKey)],
    make: &dyn Fn(&SimConfig, u32) -> Box<dyn Kept>,
    checker: bool,
) -> (Vec<f64>, Vec<f64>, usize) {
    let mut kept: Vec<Box<dyn Kept>> = jobs.iter().map(|(sim, copy, _)| make(sim, *copy)).collect();
    let mut cache = QuadCache::default();
    let (mut integration, mut presentation) = (Vec::new(), Vec::new());
    for frame in 1..=FRAMES {
        let t = Instant::now();
        let bodies: Vec<_> = kept
            .iter_mut()
            .zip(jobs)
            .map(|(k, (_, _, key))| {
                let phase = (checker && frame > 1).then(|| Checker::at(key.address, [N; 2], frame));
                k.to_checkered(Some(frame), phase, &Cancel::new())
                    .expect("the landing")
                    .expect("not cancelled")
            })
            .collect();
        integration.push(ms(t.elapsed()));
        let t = Instant::now();
        for ((_, _, key), body) in jobs.iter().zip(bodies) {
            cache.insert(
                key.clone()
                    .at_landing(Some(frame))
                    .checkered_if(checker && frame > 1),
                Body::Stored(body),
            );
        }
        presentation.push(ms(t.elapsed()));
        if frame % 50 == 0 {
            eprintln!(
                "{name}: frame {frame}, integration {:.1} ms",
                integration.last().unwrap()
            );
        }
    }
    let bytes = kept.iter().map(|k| k.bytes()).sum();
    (integration, presentation, bytes)
}

fn window(v: &[f64], k: u32) -> f64 {
    p50(v[(k - 4 - 1) as usize..(k + 4) as usize].to_vec())
}

fn report(name: &str, quads: usize, integration: &[f64], presentation: &[f64], bytes: usize) {
    println!(
        "\n{name} ({} quad copies, {N}² each):",
        quads * COPIES as usize
    );
    for k in AT {
        println!(
            "  landing {k:>3} (frames {}..={}): integration p50 {:>9.2} ms, presentation p50 {:>7.3} ms",
            k - 4,
            k + 4,
            window(integration, k),
            window(presentation, k)
        );
    }
    let (i8, i128) = (window(integration, 8), window(integration, 128));
    println!(
        "  all {FRAMES} frames: integration p50 {:.2} ms, presentation p50 {:.3} ms",
        p50(integration.to_vec()),
        p50(presentation.to_vec())
    );
    println!(
        "  landing 128 over landing 8: {:.3}× (criterion ≤ 1.5×: {})",
        i128 / i8,
        if i128 <= 1.5 * i8 { "PASS" } else { "FAIL" }
    );
    let scale = (HIGH_QUADS / quads) as f64;
    println!(
        "  kept bytes: {:.2} MiB here, {:.1} KiB a quad copy, {:.1} B a sample; the High view's 64 quad copies {:.1} MiB",
        bytes as f64 / 1048576.0,
        bytes as f64 / 1024.0 / (quads * COPIES as usize) as f64,
        bytes as f64 / (quads * COPIES as usize * N * N) as f64,
        bytes as f64 * scale / 1048576.0
    );
    println!(
        "  the High view's integration a frame, scaled ×{scale}: landing 8 {:.0} ms, landing 128 {:.0} ms",
        i8 * scale,
        i128 * scale
    );
}

fn main() {
    let quads = arg("--quads").unwrap_or(1).clamp(1, HIGH_QUADS);
    let reps = arg("--reps").unwrap_or(5).max(1);
    let survey = std::env::args().any(|a| a == "--survey");
    let jobs = quad_copies(quads);
    println!(
        "kept_measure: {quads} quads × {COPIES} copies, N = {N}, Δ_sync 1/8, horizon {HORIZON}, {FRAMES} frames, \
         {} threads",
        std::thread::available_parallelism().map_or(0, |n| n.get())
    );

    let cpu = |sim: &SimConfig, copy: u32| -> Box<dyn Kept> {
        Box::new(CpuKept::new(sim, [N; 2], copy).expect("the kept march"))
    };
    if std::env::args().any(|a| a == "--checker") {
        checker_arms("CPU", quads, &jobs, &cpu);
        if survey {
            let field = SurveyField::new(OnCpu);
            checker_arms(
                "survey on the host's lanes (the GPU's code, one thread)",
                quads,
                &jobs,
                &|sim, copy| {
                    field
                        .kept(sim, [N; 2], copy)
                        .expect("the survey keeps its march")
                        .expect("the kept survey")
                },
            );
        }
        return;
    }
    let (i, p, b) = kept_arm("kept, CPU", &jobs, &cpu, false);
    report("Kept march, CPU", quads, &i, &p, b);

    println!(
        "\nFrom 0, CPU ({} quad copies), {reps} frames each:",
        jobs.len()
    );
    let mut zero = Vec::new();
    for k in AT {
        let times: Vec<f64> = (0..reps)
            .map(|_| {
                let t = Instant::now();
                for (sim, copy, _) in &jobs {
                    Cpu.stored_at(sim, [N; 2], *copy, Some(k), &Cancel::new())
                        .expect("the march from 0")
                        .expect("not cancelled");
                }
                ms(t.elapsed())
            })
            .collect();
        let m = p50(times);
        println!("  landing {k:>3}: integration p50 {m:>10.2} ms");
        zero.push(m);
    }
    println!(
        "  landing 128 over landing 8: {:.2}× (the growth the kept march removes)",
        zero[2] / zero[0]
    );
    for (k, z) in AT.iter().zip(&zero) {
        println!(
            "  landing {k:>3}: from 0 over kept {:.1}×",
            z / window(&i, *k)
        );
    }

    if survey {
        let field = SurveyField::new(OnCpu);
        let (i, p, b) = kept_arm(
            "kept survey, host lanes",
            &jobs,
            &|sim, copy| {
                field
                    .kept(sim, [N; 2], copy)
                    .expect("the survey keeps its march")
                    .expect("the kept survey")
            },
            false,
        );
        report(
            "Kept survey on the host's lanes (the GPU's code, one thread; bytes are the device's)",
            quads,
            &i,
            &p,
            b,
        );
    }
}

/// The kept arm with the checkerboard off and on ([the module](self)): each p50 and on over off.
fn checker_arms(
    name: &str,
    quads: usize,
    jobs: &[(SimConfig, u32, QuadKey)],
    make: &dyn Fn(&SimConfig, u32) -> Box<dyn Kept>,
) {
    let (i_off, p_off, b_off) = kept_arm(&format!("{name}, mask off"), jobs, make, false);
    let (i_on, p_on, b_on) = kept_arm(&format!("{name}, mask on"), jobs, make, true);
    let (io, ii) = (p50(i_off.clone()), p50(i_on.clone()));
    let (po, pi) = (p50(p_off.clone()), p50(p_on.clone()));
    let frame_off = p50(i_off.iter().zip(&p_off).map(|(a, b)| a + b).collect());
    let frame_on = p50(i_on.iter().zip(&p_on).map(|(a, b)| a + b).collect());
    println!(
        "\nCheckerboard, {name} ({} quad copies, {N}² each, {FRAMES} frames):",
        quads * COPIES as usize
    );
    println!(
        "  integration p50: off {io:.2} ms, on {ii:.2} ms, on/off {:.3}×",
        ii / io
    );
    println!(
        "  presentation p50 (engine's part): off {po:.3} ms, on {pi:.3} ms, on/off {:.3}×",
        pi / po
    );
    for k in AT {
        println!(
            "  landing {k:>3} (frames {}..={}): integration p50 off {:.2} ms, on {:.2} ms, on/off {:.3}×",
            k - 4,
            k + 4,
            window(&i_off, k),
            window(&i_on, k),
            window(&i_on, k) / window(&i_off, k)
        );
    }
    let r = frame_on / frame_off;
    println!(
        "  frame p50: off {frame_off:.2} ms, on {frame_on:.2} ms, on/off {r:.3}× (criterion ≤ 0.6×: {})",
        if r <= 0.6 { "PASS" } else { "FAIL" }
    );
    let ri = ii / io;
    println!(
        "  integration on/off {ri:.3}× (prediction 0.85× to 1.15×: {})",
        if (0.85..=1.15).contains(&ri) {
            "PASS"
        } else {
            "FAIL"
        }
    );
    println!(
        "  kept bytes: off {b_off} B, on {b_on} B ({})",
        if b_off == b_on { "equal" } else { "DIFFER" }
    );
}
