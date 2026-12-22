//! `cargo xtask bench telemetry-overhead`: what measuring and writing one frame's record costs. A measurement: it
//! reports, and never fails on the number.
//!
//! **The criterion, written before the run:** the 99th percentile of the instrumentation of one frame is at most 1 % of
//! a 60 Hz frame, 0.167 ms.
//!
//! **What it times.** A frame's record as an app's frame fills it, around no work: fifteen scopes, three in each of the
//! five stages, and four events, through [`render::frame_record::FrameClock`]; the counts moved into it; and the record
//! written through [`Bounded`] to a file in the temporary directory, every frame moving, so every one is written. Two
//! thousand frames to warm up, then twenty thousand timed one by one. The file is read back at the end: every stage of
//! every frame has its time. The per-pixel histogram count and the GPU's readback are not here: a GPU counts them.

use std::fs::File;
use std::io::BufWriter;
use std::time::{Duration, Instant};

use engine::contract::profile::{percentile, read, Flush, Stage};
use engine::telemetry::record::FrameCounts;
use engine::telemetry::session::{build, header, host};
use engine::telemetry::writer::{Bounded, IdleKeep};
use render::frame_record::FrameClock;

const WARM: usize = 2_000;
const FRAMES: usize = 20_000;
/// A 60 Hz frame, ms, and the share of it the instrumentation may take.
const FRAME_MS: f64 = 16.7;
const SHARE: f64 = 0.01;

fn main() -> Result<(), String> {
    let path =
        std::env::temp_dir().join(format!("telemetry_overhead_{}.jsonl", std::process::id()));
    let result = run(&path);
    // The trace is the bench's own scratch.
    let _ = std::fs::remove_file(&path);
    result
}

fn run(path: &std::path::Path) -> Result<(), String> {
    let head = header(
        None,
        &host().map_err(|e| e.to_string())?,
        build("unknown", "release", ""),
        Default::default(),
    )
    .map_err(|e| e.to_string())?;
    let flush = Flush {
        frames: 60,
        interval: Duration::from_secs(1),
    };
    let file = File::create(path).map_err(|e| e.to_string())?;
    let mut file = Bounded::start(
        BufWriter::new(file),
        &head,
        flush,
        IdleKeep::default(),
        Instant::now(),
    )
    .map_err(|e| e.to_string())?;
    let mut clock = FrameClock::new(false);
    let mut counts = FrameCounts::new(64);
    let (mut measured, mut total) = (Vec::new(), Vec::new());
    for i in 0..WARM + FRAMES {
        let start = Instant::now();
        let mut timer = clock.begin();
        for stage in Stage::ALL {
            for name in ["quadtree", "readback", "stain"] {
                timer.time(stage, name, || std::hint::black_box(()));
            }
        }
        for _ in 0..4 {
            timer.event(Stage::Integrate, "quad_submitted", None);
        }
        let mut record = clock.finish(timer).clone();
        counts.take_into(&mut record);
        record.camera_delta = 1.0 / 3.0;
        let recorded = start.elapsed();
        file.frame(&record, true, Instant::now())
            .map_err(|e| e.to_string())?;
        let written = start.elapsed();
        if i >= WARM {
            measured.push(recorded.as_secs_f64() * 1e3);
            total.push(written.as_secs_f64() * 1e3);
        }
    }
    drop(file.finish(&None, &None).map_err(|e| e.to_string())?);

    let bytes = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    let trace = read(File::open(path).map_err(|e| e.to_string())?)
        .map_err(|e| format!("the trace: {e}"))?;
    let timed = trace
        .frames
        .iter()
        .filter(|f| {
            let s = &f.stage_ms;
            [s.integrate, s.reduce, s.colour, s.upload]
                .iter()
                .all(|&ms| ms > 0.0)
                && s.present.is_some_and(|ms| ms > 0.0)
        })
        .count();
    println!(
        "{} frames written, {bytes} bytes, {} a frame; {timed} have a time above 0 in all five stages",
        trace.frames.len(),
        bytes / trace.frames.len().max(1) as u64
    );
    for (what, ms) in [("measuring", &measured), ("measuring and writing", &total)] {
        let p = |k| percentile(ms, k).unwrap_or(f64::NAN);
        println!(
            "{what}: p50 {:.4} ms, p95 {:.4} ms, p99 {:.4} ms, max {:.4} ms",
            p(50),
            p(95),
            p(99),
            p(100)
        );
    }
    let p99 = percentile(&total, 99).unwrap_or(f64::NAN);
    let limit = SHARE * FRAME_MS;
    println!(
        "criterion, p99 at most {limit:.3} ms (1 % of {FRAME_MS} ms): {}",
        if p99 <= limit { "met" } else { "NOT met" }
    );
    Ok(())
}
