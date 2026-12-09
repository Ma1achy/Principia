//! The bounded telemetry file and the frame record's `d_min` counters. The session is test input, not a register
//! constant. Each test registers the control that must make it fail.

use std::time::{Duration, Instant};

use kernel::payload::DminCounters;
use render::frame_record::{blank, FrameRecord};

use crate::contract::profile::{self, Flush, SessionHeader, Trace};
use crate::telemetry::bounded::{default_stride, is_moving, record_dmin, Bounded};

const FLUSH: Flush = Flush {
    frames: 60,
    interval: Duration::from_secs(1),
};

fn header() -> SessionHeader {
    let line = r#"{"schema":"principia-profile-v1","header":{"device":{"gpu":null,"cpu":"test cpu","cpu_cores_available":4,"cpu_cores_total":null,"gpu_cores":null,"memory":null},"backend":{"api":"none","driver":null},"precision":null,"fast_math":{"setting":"off","compiled":null},"build":{"commit":"0123abc","profile":"dev","features":[]},"display":null,"config":{"scenario":"test","frames":0}}}"#;
    profile::read(format!("{line}\n").as_bytes())
        .expect("the fixture header reads")
        .header
}

/// A 10-minute session at 60 fps: six cycles of 1500 moving frames (25 s of pan) then 4500 still ones (75 s idle).
fn session() -> Vec<FrameRecord> {
    (0..36_000u64)
        .map(|i| FrameRecord {
            camera_delta: if i % 6000 < 1500 { 0.5 } else { 0.0 },
            frame_ms: 16.0,
            ..blank(i)
        })
        .collect()
}

/// The session written through a stream that keeps one still frame in `stride`, and what the reader gets back.
fn written(stride: u32, keep_moving: bool) -> (Vec<u8>, Trace) {
    let mut bounded = Bounded::start(Vec::new(), &header(), FLUSH, stride, Instant::now()).unwrap();
    for frame in session() {
        if keep_moving {
            bounded.frame(&frame, Instant::now()).unwrap();
        } else {
            // The broken policy: the stride applied to moving frames too.
            let thinned = FrameRecord {
                camera_delta: 0.0,
                ..frame.clone()
            };
            if frame.frame % u64::from(stride) == 0 {
                bounded.frame(&thinned, Instant::now()).unwrap();
            }
        }
    }
    let (bytes, _) = bounded.finish(&None, &None).unwrap();
    let trace = profile::read(bytes.as_slice()).unwrap();
    (bytes, trace)
}

/// Criterion, fixed before the run: with the register's stride, the file keeps every one of the 9000 moving frames and
/// 75 of each still stretch's 4500 (its first and every 60th): 9450 frames in all; its size is at most 27 % of the
/// unbounded file's (9450 of 36 000 is 26.25 %); the first still frame after each pan is kept.
fn check_bounded(run: impl Fn(u32) -> (Vec<u8>, Trace)) {
    let (unbounded, _) = run(1);
    let (bytes, trace) = run(default_stride());
    println!(
        "bounded {} B ({} frames) against {} B unbounded",
        bytes.len(),
        trace.frames.len(),
        unbounded.len()
    );
    let moving: Vec<u64> = trace
        .frames
        .iter()
        .filter(|f| is_moving(f))
        .map(|f| f.frame)
        .collect();
    assert_eq!(moving.len(), 9000, "every moving frame is kept");
    assert_eq!(trace.frames.len(), 9450, "the kept frames");
    assert!(
        trace.frames.iter().any(|f| f.frame == 1500),
        "a still stretch's first frame is kept"
    );
    assert!(
        bytes.len() * 100 <= unbounded.len() * 27,
        "the bounded file is {} B against {} B unbounded",
        bytes.len(),
        unbounded.len()
    );
}

#[test]
fn telemetry_bounded() {
    check_bounded(|stride| written(stride, true));
}

validation::negative_control!(
    telemetry_bounded,
    "a stride that thins the moving frames must fail",
    expected = "every moving frame is kept",
    check_bounded(|stride| written(stride, false))
);

/// Criterion: a stride of 0 or 1 keeps all of the first 200 frames, still ones among them, and the rolled-up count
/// is 0.
fn check_stride_of_one(stride: u32) {
    let mut bounded = Bounded::start(Vec::new(), &header(), FLUSH, stride, Instant::now()).unwrap();
    for frame in session().iter().skip(1500).take(200) {
        bounded.frame(frame, Instant::now()).unwrap();
    }
    let (_, kept) = bounded.finish(&None, &None).unwrap();
    assert_eq!(
        (kept.written, kept.rolled_up),
        (200, 0),
        "a stride of one keeps all"
    );
}

#[test]
fn stride_of_one_keeps_all() {
    check_stride_of_one(0);
    check_stride_of_one(1);
}

validation::negative_control!(
    stride_of_one_keeps_all,
    "a stride of 60 must fail",
    expected = "a stride of one keeps all",
    check_stride_of_one(60)
);

/// Criterion: a frame whose march packed one NaN and one negative `d_min` records 1 and 1; the next frame, with neither,
/// records 0 and 0.
fn check_dmin(record: impl Fn(&mut FrameRecord, &mut DminCounters)) {
    let mut counters = DminCounters::new();
    counters.increment_nan_unset();
    counters.increment_negative_floored();
    let mut first = blank(0);
    record(&mut first, &mut counters);
    assert_eq!(
        (first.dmin_nan_unset, first.dmin_negative_floored),
        (1, 1),
        "the first frame's counters"
    );
    let mut second = blank(1);
    record(&mut second, &mut counters);
    assert_eq!(
        (second.dmin_nan_unset, second.dmin_negative_floored),
        (0, 0),
        "the next frame's counters"
    );
}

#[test]
fn frame_dmin_counters() {
    check_dmin(record_dmin);
}

validation::negative_control!(
    frame_dmin_counters,
    "counters that are not reset between frames must fail",
    expected = "the next frame's counters",
    check_dmin(|frame, counters| {
        let (a, b) = counters.read();
        frame.dmin_nan_unset = a;
        frame.dmin_negative_floored = b;
    })
);
