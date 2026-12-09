//! `cargo xtask bench dispatch-chunk`: the chunked survey's per-chunk durations on this machine's adapter, against the
//! chunk bound (`engine::field::CHUNK_SUBSTEPS`). Run it on the owner's Mac (Metal); a number read on lavapipe is lavapipe's, never a
//! GPU's. A measurement: it reports, and never fails on the number.
//!
//! **What it times.** A grid of quads whose samples are a perturbed figure-eight, each its own start (a spread of
//! outcomes: bounded, collision, escape), marched by `Survey::run_chunked` at the register's chunk and at a quarter and
//! four times it. Each round is one submission waited on, as the chunked march submits it, so a round's wall time is
//! what a watchdog sees. The slowest round of each size is the number to set against the device's limit: the bound is
//! right where the slowest round at the register's chunk sits well under it.

use std::path::Path;
use std::time::Instant;

use engine::contract::fast_math::FastMath;
use engine::field::CHUNK_SUBSTEPS;
use engine::first_slice::{narrow, uniforms};
use engine::flat_grid::{FlatGrid, Slots, Survey, SurveyPipelines};
use validation::gpu::GpuHarness;

/// The grid's depth: `4^depth` quads of 64 samples.
const DEPTH: u32 = 4;
/// The horizon, in macro-steps' time: the default key's.
const T: f64 = 5.0;

fn main() -> Result<(), String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let wgsl = std::fs::read_to_string(root.join("target/spirv/survey.wgsl")).map_err(|e| {
        format!("target/spirv/survey.wgsl: {e}; run `cargo xtask build-kernel` first")
    })?;
    let h = GpuHarness::new().map_err(|e| e.to_string())?;
    eprintln!("{}", h.adapter_info());
    let pipelines = SurveyPipelines::new(
        h.device(),
        &wgsl,
        engine::variants::ModuleLoader::from_dir(root.join("target/spirv")),
        FastMath::default(),
    )
    .map_err(|e| e.to_string())?;
    if !pipelines.chunked() {
        return Err("the kernel's survey module has no chunked entry".into());
    }
    let key = uniforms(T).map_err(|e| e.to_string())?;
    let (horizon, n_max) = (key.loop_values.horizon_steps, key.loop_values.n_max);
    let grid = FlatGrid::new(DEPTH);
    let eight = validation::drift::figure_eight().ic;
    let mut slots = Slots::with_capacity(grid.samples());
    for i in 0..grid.samples() {
        let mut ic = eight;
        ic.p[2][0] += 0.3 * (i as f64 / grid.samples() as f64);
        slots.push(&narrow(&ic), None, key.radius, horizon);
    }
    println!(
        "{} samples, horizon {horizon} macro-steps, N_max {n_max}; chunk bound {CHUNK_SUBSTEPS} substeps a thread",
        grid.samples()
    );
    for (label, work) in [
        ("a quarter of the bound", CHUNK_SUBSTEPS / 4),
        ("the bound", CHUNK_SUBSTEPS),
        ("four times the bound", CHUNK_SUBSTEPS * 4),
    ] {
        let mut survey =
            Survey::new(h.device(), &grid, &key, 0, &slots, false).map_err(|e| e.to_string())?;
        survey
            .enable_chunking(h.device(), work)
            .map_err(|e| e.to_string())?;
        let mut round = Instant::now();
        let mut ms = Vec::new();
        survey
            .run_chunked(h.device(), h.queue(), &pipelines, |_| {
                ms.push(round.elapsed().as_secs_f64() * 1000.0);
                round = Instant::now();
                true
            })
            .map_err(|e| e.to_string())?;
        ms.sort_by(f64::total_cmp);
        let total: f64 = ms.iter().sum();
        println!(
            "{label}: {work} substeps a chunk, {} rounds; round ms: median {:.2}, slowest {:.2}; march {:.1} ms",
            ms.len(),
            ms[ms.len() / 2],
            ms[ms.len() - 1],
            total
        );
    }
    Ok(())
}
