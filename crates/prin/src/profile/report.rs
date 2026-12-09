//! `prin profile report PATH`: a trace's frame times as percentiles, moving frames apart from still ones. The headline
//! is the fraction of moving frames over 41.7 ms, the 24 fps floor. Still frames are reported beside it, never mixed
//! in: a camera at rest is cheap, and averaging it in would hide a slow pan. Percentiles are nearest-rank
//! ([`percentile`]), the one percentile code of `prin profile diff`.

use std::fs;
use std::path::Path;
use std::process::ExitCode;

use engine::contract::profile::{self, percentile, FrameRecord, Trace};
use engine::telemetry::bounded::is_moving;

/// The frame time past which a moving frame counts against the headline, in milliseconds.
const OVER_MS: f64 = 41.7;

/// One class of frames' summary.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Split {
    /// How many frames.
    pub frames: usize,
    /// The percentiles of `frame_ms`, `None` for no frames.
    pub p50: Option<f64>,
    pub p95: Option<f64>,
    pub p99: Option<f64>,
    pub max: Option<f64>,
    /// The fraction of frames over [`OVER_MS`], `None` for no frames.
    pub frac_over: Option<f64>,
}

/// The summary of `frames`' `frame_ms`.
pub(crate) fn summarise(frames: &[&FrameRecord]) -> Split {
    let ms: Vec<f64> = frames.iter().map(|f| f.frame_ms).collect();
    let over = ms.iter().filter(|m| **m > OVER_MS).count();
    Split {
        frames: ms.len(),
        p50: percentile(&ms, 50),
        p95: percentile(&ms, 95),
        p99: percentile(&ms, 99),
        max: percentile(&ms, 100),
        frac_over: (!ms.is_empty()).then(|| over as f64 / ms.len() as f64),
    }
}

/// The moving frames' summary and the still frames'.
pub(crate) fn report(trace: &Trace) -> (Split, Split) {
    let (moving, still): (Vec<&FrameRecord>, Vec<&FrameRecord>) =
        trace.frames.iter().partition(|f| is_moving(f));
    (summarise(&moving), summarise(&still))
}

fn line(name: &str, s: &Split) -> String {
    let ms = |v: Option<f64>| v.map_or("-".to_owned(), |v| format!("{v:.2}"));
    format!(
        "{name}: frames {} p50 {} p95 {} p99 {} max {} frac_frames_over_41.7ms {}",
        s.frames,
        ms(s.p50),
        ms(s.p95),
        ms(s.p99),
        ms(s.max),
        s.frac_over.map_or("-".to_owned(), |f| format!("{f:.4}")),
    )
}

/// `prin profile report PATH`.
pub(crate) fn main(path: &Path) -> Result<ExitCode, String> {
    let bytes = fs::read(path)
        .map_err(|e| format!("prin profile report: cannot read {}: {e}", path.display()))?;
    let trace = profile::read(bytes.as_slice()).map_err(|e| {
        format!(
            "prin profile report: {} is not profiler schema v1: {e}",
            path.display()
        )
    })?;
    let (moving, still) = report(&trace);
    println!("{}\n{}", line("moving", &moving), line("still", &still));
    Ok(ExitCode::SUCCESS)
}
