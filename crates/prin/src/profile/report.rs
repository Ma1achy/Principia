//! `prin profile report PATH`: the frame times of a trace as p50, p95, p99 and max (never a mean, which hides stutter),
//! over all frames and over moving and still ones apart (`camera_delta > 0`), each stage's over all, and the headline:
//! the fraction of moving frames over the 24 fps floor, 41.7 ms. A batch render's trace has no moving frame, so its
//! headline is absent, never 0.
//!
//! A bounded session file thins its idle frames, so its still and all-frame percentiles are over the frames kept, which
//! lean to the first after a motion; the report says how many the file left out. A session cut off while idle has a
//! last stretch the file cannot tell of.

use std::fmt::Write as _;
use std::fs::File;
use std::path::Path;
use std::process::ExitCode;

use engine::contract::profile::{self, percentile, FrameRecord, Session, Stage, Trace};

/// The 24 fps hard floor, ms, as the headline's name gives it.
const FLOOR_MS: f64 = 41.7;

/// A set of times' p50, p95, p99 and max.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Times {
    count: usize,
    p50: f64,
    p95: f64,
    p99: f64,
    max: f64,
}

impl Times {
    /// `None` where there is no time.
    fn of(ms: &[f64]) -> Option<Self> {
        Some(Self {
            count: ms.len(),
            p50: percentile(ms, 50)?,
            p95: percentile(ms, 95)?,
            p99: percentile(ms, 99)?,
            max: percentile(ms, 100)?,
        })
    }
}

/// What a trace's frame times say.
#[derive(Clone, Debug, PartialEq)]
struct Report {
    all: Option<Times>,
    moving: Option<Times>,
    still: Option<Times>,
    /// Of the moving frames, how many are over [`FLOOR_MS`].
    moving_over: usize,
    /// Each stage's times, in the frames that have it.
    stages: [Option<Times>; 5],
    /// The frame indices between the first and the last with no record.
    left_out: u64,
}

impl Report {
    fn of(frames: &[FrameRecord]) -> Self {
        let ms = |keep: &dyn Fn(&FrameRecord) -> bool| -> Vec<f64> {
            frames
                .iter()
                .filter(|f| keep(f))
                .map(|f| f.frame_ms)
                .collect()
        };
        let moving = ms(&|f| f.camera_delta > 0.0);
        let stage = |s: Stage| {
            let of: Vec<f64> = frames
                .iter()
                .filter_map(|f| match s {
                    Stage::Integrate => Some(f.stage_ms.integrate),
                    Stage::Reduce => Some(f.stage_ms.reduce),
                    Stage::Colour => Some(f.stage_ms.colour),
                    Stage::Upload => Some(f.stage_ms.upload),
                    Stage::Present => f.stage_ms.present,
                })
                .collect();
            Times::of(&of)
        };
        let span = match (frames.first(), frames.last()) {
            (Some(a), Some(b)) => (b.frame.saturating_sub(a.frame)).saturating_add(1),
            _ => 0,
        };
        Self {
            all: Times::of(&ms(&|_| true)),
            moving_over: moving.iter().filter(|&&t| t > FLOOR_MS).count(),
            moving: Times::of(&moving),
            still: Times::of(&ms(&|f| f.camera_delta <= 0.0)),
            stages: Stage::ALL.map(stage),
            left_out: span.saturating_sub(frames.len() as u64),
        }
    }

    /// The fraction of moving frames over the floor; `None` where no frame moved.
    fn headline(&self) -> Option<f64> {
        self.moving
            .map(|m| self.moving_over as f64 / m.count as f64)
    }

    fn text(&self) -> String {
        let mut out = String::new();
        let mut line = |name: &str, times: Option<Times>| {
            let _ = match times {
                Some(t) => writeln!(
                    out,
                    "{name}: p50 {:.3} ms, p95 {:.3} ms, p99 {:.3} ms, max {:.3} ms ({} frames)",
                    t.p50, t.p95, t.p99, t.max, t.count
                ),
                None => writeln!(out, "{name}: no frames"),
            };
        };
        line("frame", self.all);
        line("frame, moving", self.moving);
        line("frame, still", self.still);
        for (stage, times) in Stage::ALL.iter().zip(self.stages) {
            line(&format!("stage {}", stage.key()), times);
        }
        let _ = match (self.headline(), self.moving) {
            (Some(f), Some(m)) => writeln!(
                out,
                "frac_frames_over_41.7ms, moving: {f:.4} ({} of {})",
                self.moving_over, m.count
            ),
            _ => writeln!(out, "frac_frames_over_41.7ms, moving: no moving frames"),
        };
        if self.left_out > 0 {
            let _ = writeln!(
                out,
                "{} frames have no record: the times are over the frames kept, and the still ones lean to those just after a motion",
                self.left_out
            );
        }
        out
    }
}

/// `prin profile report PATH`.
pub(crate) fn main(path: &Path) -> Result<ExitCode, String> {
    let at = path.display();
    let file =
        File::open(path).map_err(|e| format!("prin profile report: cannot read {at}: {e}"))?;
    let trace: Trace = profile::read(file)
        .map_err(|e| format!("prin profile report: {at} is not profiler schema v1: {e}"))?;
    if trace.session == Session::Incomplete {
        println!("session incomplete");
    }
    if trace.dropped_bytes > 0 {
        println!(
            "the last line was cut off: {} bytes dropped",
            trace.dropped_bytes
        );
    }
    print!("{}", Report::of(&trace.frames).text());
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A frame of `ms`, moving or not, as [`super::super::run`]'s batch frame otherwise.
    fn frame(index: u64, ms: f64, moving: bool) -> FrameRecord {
        let mut f = super::super::run::synthetic_frame(index);
        f.frame_ms = ms;
        f.camera_delta = if moving { 0.25 } else { 0.0 };
        f.stage_ms.integrate = ms / 2.0;
        f
    }

    /// Twenty moving frames of 1 to 19 ms and 50 ms, one of them at the floor exactly in place of 19; ten still ones of
    /// 100 to 109 ms. By nearest rank: moving p50 is the 10th, 10; p95 the 19th, 41.7; p99 and max the 20th, 50; still
    /// p50 104, p95, p99 and max 109; all: p50 the 15th, 15, p95 the 29th, 108, max 109. One of the twenty is over the
    /// floor: 41.7 is at it.
    fn log() -> Vec<FrameRecord> {
        let moving = (1..=18).map(f64::from).chain([41.7, 50.0]);
        let still = (100..110).map(f64::from);
        let times = still
            .map(|t| (t, false))
            .chain(moving.map(|t| (t, true)))
            .collect::<Vec<_>>();
        (0..).zip(times).map(|(i, (t, m))| frame(i, t, m)).collect()
    }

    fn check_report(report: impl Fn(&[FrameRecord]) -> Report) {
        let r = report(&log());
        let times = |count, p50, p95, p99, max| {
            Some(Times {
                count,
                p50,
                p95,
                p99,
                max,
            })
        };
        assert_eq!(
            r.moving,
            times(20, 10.0, 41.7, 50.0, 50.0),
            "the moving frames' percentiles"
        );
        assert_eq!(
            r.still,
            times(10, 104.0, 109.0, 109.0, 109.0),
            "the still frames' percentiles"
        );
        assert_eq!(r.all, times(30, 15.0, 108.0, 109.0, 109.0));
        assert_eq!(r.stages[0], times(30, 7.5, 54.0, 54.5, 54.5));
        assert_eq!(r.stages[4], None, "a batch frame has no present stage");
        assert_eq!(r.headline(), Some(0.05), "the headline");
        assert_eq!(r.left_out, 0);
    }

    #[test]
    fn report_percentiles() {
        check_report(Report::of);
    }

    validation::negative_control!(
        report_percentiles,
        "a headline over every frame, the still ones too, must fail",
        expected = "the headline",
        check_report(|frames| Report {
            moving_over: frames.iter().filter(|f| f.frame_ms > FLOOR_MS).count(),
            ..Report::of(frames)
        })
    );

    #[cfg(feature = "controls")]
    mod split {
        use super::*;

        validation::negative_control!(
            report_percentiles,
            "a report that does not split moving from still must fail",
            expected = "the moving frames' percentiles",
            check_report(|frames| {
                let r = Report::of(frames);
                Report { moving: r.all, ..r }
            })
        );
    }

    /// A trace with no moving frame, a batch render's, has no headline and says so; one whose frame indices skip says
    /// how many have no record.
    fn check_absences(text: impl Fn(&[FrameRecord]) -> String) {
        let batch: Vec<_> = (0..3).map(|i| frame(i, 50.0, false)).collect();
        let got = text(&batch);
        assert!(
            got.contains("frac_frames_over_41.7ms, moving: no moving frames"),
            "a batch render has a headline: {got}"
        );
        assert!(!got.contains("no record"));
        let thinned = [frame(0, 1.0, true), frame(60, 1.0, true)];
        let got = text(&thinned);
        assert!(
            got.contains("59 frames have no record"),
            "the frames left out are not told: {got}"
        );
        assert!(text(&[]).starts_with("frame: no frames\n"));
    }

    #[test]
    fn report_says_what_is_absent() {
        check_absences(|frames| Report::of(frames).text());
    }

    validation::negative_control!(
        report_says_what_is_absent,
        "a headline of 0 where nothing moved must fail",
        expected = "a batch render has a headline",
        check_absences(|frames| Report::of(frames)
            .text()
            .replace("no moving frames", "0.0000"))
    );
}
