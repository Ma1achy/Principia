//! What a frame's record is filled from, and the bounded file: the histogram's bins, the per-frame reset, the `d_min`
//! counters, the camera's motion, and a long session's size with every motion frame kept.

#[cfg(feature = "controls")]
use std::cell::Cell;
use std::io::{self, Write};
use std::time::{Duration, Instant};

use kernel::payload::set_d_min_release;
use render::frame_record::blank;

use crate::contract::profile::{read, Flush, FrameRecord, SessionHeader};
use crate::telemetry::record::{camera_delta, substep_bin, FrameCounts};
use crate::telemetry::session::{build, header, Host};
use crate::telemetry::writer::{Bounded, IdleKeep};

/// At a cap of 64, `4k` is the first count of bin `k` and `4k − 1` the last of the bin below, 63 is in bin 15 and a cap
/// hit alone in bin 16; at 50, no multiple of 16, a count is in bin `⌊16n/50⌋`.
fn check_bins(bin: impl Fn(u32, u32) -> usize) {
    for k in 0..16u32 {
        assert_eq!(bin(4 * k, 64), k as usize, "a bin's lower edge");
        assert_eq!(bin(4 * k + 3, 64), k as usize, "a bin's last count");
    }
    assert_eq!(bin(64, 64), 16, "a cap hit is not in its own bin");
    for (n, want) in [(24, 7), (25, 8), (46, 14), (47, 15), (49, 15), (50, 16)] {
        assert_eq!(bin(n, 50), want, "{n} substeps of 50 in the wrong bin");
    }
}

#[test]
fn frame_substep_histogram_bins() {
    check_bins(substep_bin);
}

validation::negative_control!(
    frame_substep_histogram_bins,
    "an integer bin width must fail at a cap that is no multiple of 16",
    expected = "substeps of 50 in the wrong bin",
    check_bins(|n, cap| if n >= cap {
        16
    } else {
        (n / (cap / 16)) as usize
    })
);

#[cfg(feature = "controls")]
mod cap_hit {
    use super::*;

    validation::negative_control!(
        frame_substep_histogram_bins,
        "a cap hit counted among the counts below it must fail",
        expected = "a cap hit is not in its own bin",
        check_bins(|n, cap| substep_bin(n, cap).min(15))
    );
}

#[cfg(feature = "controls")]
mod lower_edge {
    use super::*;

    validation::negative_control!(
        frame_substep_histogram_bins,
        "a bin closed at its upper edge must fail",
        expected = "a bin's lower edge",
        check_bins(|n, cap| substep_bin(n.saturating_sub(1), cap))
    );
}

/// Two frames through one [`FrameCounts`]: the first packs a NaN and a negative `d_min` and has pixels in three bins;
/// the second neither, and one pixel. Each record has its own frame's counts alone.
fn check_per_frame(take: impl Fn(&mut FrameCounts, &mut FrameRecord)) {
    let mut counts = FrameCounts::new(64);
    let pixels = [0, 3, 30, 64, 64];
    for n in pixels {
        counts.pixel(n);
    }
    for d in [f32::NAN, -1.0, 0.5] {
        set_d_min_release(0, d, counts.dmin());
    }
    let mut first = blank(0);
    take(&mut counts, &mut first);
    let bins = first.substep_histogram.expect("the frame has a histogram");
    assert_eq!((bins[0], bins[7], bins[16]), (2, 1, 2));
    assert_eq!(bins.iter().sum::<u32>() as usize, pixels.len());
    assert_eq!((first.dmin_nan_unset, first.dmin_negative_floored), (1, 1));

    counts.pixel(10);
    set_d_min_release(0, 0.5, counts.dmin());
    let mut second = blank(1);
    take(&mut counts, &mut second);
    let mut want = [0; 17];
    want[2] = 1;
    assert_eq!(
        second.substep_histogram,
        Some(want),
        "the next frame's histogram is not its own"
    );
    assert_eq!(
        (second.dmin_nan_unset, second.dmin_negative_floored),
        (0, 0),
        "the next frame's d_min counts are not its own"
    );
}

#[test]
fn frame_counts_are_one_frames() {
    check_per_frame(FrameCounts::take_into);
}

/// [`FrameCounts::take_into`] with the frame before's histogram, or its `d_min` counts, left in.
#[cfg(feature = "controls")]
fn unreset(histogram: bool) -> impl Fn(&mut FrameCounts, &mut FrameRecord) {
    let before = Cell::new(([0u32; 17], 0));
    move |counts, record| {
        counts.take_into(record);
        let (bins, nan) = before.get();
        if histogram {
            let own = record.substep_histogram.as_mut().expect("a histogram");
            own.iter_mut().zip(bins).for_each(|(a, b)| *a += b);
        } else {
            record.dmin_nan_unset += nan;
        }
        before.set((
            record.substep_histogram.unwrap_or_default(),
            record.dmin_nan_unset,
        ));
    }
}

validation::negative_control!(
    frame_counts_are_one_frames,
    "a histogram not reset between frames must fail",
    expected = "the next frame's histogram is not its own",
    check_per_frame(unreset(true))
);

#[cfg(feature = "controls")]
mod dmin {
    use super::*;

    validation::negative_control!(
        frame_counts_are_one_frames,
        "d_min counts not reset between frames must fail",
        expected = "the next frame's d_min counts are not its own",
        check_per_frame(unreset(false))
    );
}

/// 0 for a view that did not move, above 0 for one that did however little, and the same for the same gesture at any
/// depth: a pan of half a width is 0.5 and a halving 1.
fn check_camera(delta: impl Fn([f64; 4], [f64; 4]) -> f64) {
    for side in [1.0, 2f64.powi(-40)] {
        let at = |x: f64, w: f64| [x * side, 0.0, (x + w) * side, w * side];
        let still = at(0.0, 1.0);
        assert_eq!(delta(still, still), 0.0, "a still view moved");
        assert_eq!(delta(still, at(0.5, 1.0)), 0.5, "a pan at width {side}");
        let halved = [0.25 * side, 0.25 * side, 0.75 * side, 0.75 * side];
        assert_eq!(delta(still, halved), 1.0, "a zoom at width {side}");
    }
    let [a, b] = [[0.0, 0.0, 1.0, 1.0], [0.0, 0.0, 1.0, 1.0f64.next_up()]];
    assert!(delta(a, b) > 0.0, "a view that moved an ulp did not move");
}

#[test]
fn frame_camera_delta_tells_motion() {
    check_camera(camera_delta);
}

validation::negative_control!(
    frame_camera_delta_tells_motion,
    "a delta in plane units must fail at depth",
    expected = "a pan at width",
    check_camera(|a, b| if a[2] - a[0] < 0.5 {
        (b[0] - a[0]).abs()
    } else {
        camera_delta(a, b)
    })
);

// ----- the bounded file -----

/// 60 fps for ten minutes: 36,000 frames, in every 20 s 2 s of pan, then 18 s idle.
const FRAMES: u64 = 36_000;
const PERIOD: u64 = 1_200;
const MOVING: u64 = 120;

/// Criterion: under 8 MiB. A [`filled`] record is about 2.1 kB, so the 3,600 motion frames alone are 7.6 MB, and every
/// frame written is 76 MB.
const BOUND: usize = 8 << 20;

fn header_of_a_session() -> SessionHeader {
    let host = Host {
        cpu: "a cpu".to_owned(),
        cpu_cores_available: 8,
        cpu_cores_total: Some(8),
        ram_bytes: Some(1 << 34),
    };
    header(None, &host, build("0", "test", ""), Default::default()).expect("a header")
}

/// Frame `i` with three scopes in each stage, as a frame of the app holds.
fn filled(i: u64) -> FrameRecord {
    use crate::contract::profile::{Scope, StageSections};
    let sections = || StageSections {
        scopes: ["quadtree", "readback", "stain"]
            .map(|name| Scope {
                name: name.to_owned(),
                start_ms: 1.0 / 3.0,
                ms: 2.0 / 3.0,
                children: Vec::new(),
            })
            .to_vec(),
        gpu_passes: Vec::new(),
        allocations: Vec::new(),
        events: Vec::new(),
    };
    let mut f = blank(i);
    f.frame_ms = 50.0 / 3.0;
    f.stage_ms.present = Some(1.0 / 3.0);
    f.stages.integrate = sections();
    f.stages.reduce = sections();
    f.stages.colour = sections();
    f.stages.upload = sections();
    f.stages.present = Some(sections());
    if i % PERIOD < MOVING {
        f.camera_delta = 1.0 / 7.0;
        f.quads_computed = 4;
    }
    f
}

/// The session written with `keep`, its bytes.
fn session(keep: IdleKeep) -> Vec<u8> {
    let start = Instant::now();
    let flush = Flush {
        frames: 60,
        interval: Duration::from_secs(1),
    };
    let mut file = Bounded::start(Vec::new(), &header_of_a_session(), flush, keep, start)
        .expect("the header is written");
    for i in 0..FRAMES {
        file.frame(&filled(i), false, start + Duration::from_secs(i) / 60)
            .expect("the frame is written");
    }
    file.finish(&None, &None).expect("the summary is written")
}

/// The file is under the bound; reads as v1; has every motion frame, unchanged; and in each idle stretch its first
/// frame and every `N`-th after it, and the session's last frame.
fn check_bounded(file: &[u8], keep: u64) {
    assert!(
        file.len() < BOUND,
        "the session's file is {} bytes, over the bound",
        file.len()
    );
    let trace = read(file).expect("the file is schema v1");
    let motion: Vec<u64> = (0..FRAMES).filter(|i| i % PERIOD < MOVING).collect();
    let got: Vec<u64> = trace
        .frames
        .iter()
        .filter(|f| f.camera_delta > 0.0)
        .map(|f| f.frame)
        .collect();
    assert_eq!(got.len(), motion.len(), "motion frames were dropped");
    assert_eq!(got, motion);
    let mut idle: Vec<u64> = (0..FRAMES)
        .filter(|i| i % PERIOD >= MOVING && (i % PERIOD - MOVING).is_multiple_of(keep))
        .collect();
    if idle.last() != Some(&(FRAMES - 1)) {
        idle.push(FRAMES - 1);
    }
    let got: Vec<u64> = trace
        .frames
        .iter()
        .filter(|f| f.camera_delta == 0.0)
        .map(|f| f.frame)
        .collect();
    assert_eq!(got, idle, "the idle frames kept");
    for f in &trace.frames {
        assert_eq!(*f, filled(f.frame), "a kept record was changed");
    }
}

#[test]
fn telemetry_bounded() {
    let file = session(IdleKeep::default());
    println!("{FRAMES} frames, a tenth moving: {} bytes", file.len());
    check_bounded(&file, u64::from(IdleKeep::default().0));
}

validation::negative_control!(
    telemetry_bounded,
    "a session with every frame written must fail the bound",
    expected = "bytes, over the bound",
    check_bounded(&session(IdleKeep(1)), 1)
);

#[cfg(feature = "controls")]
mod last_frame {
    use super::*;

    validation::negative_control!(
        telemetry_bounded,
        "a file without the session's last frame must fail",
        expected = "the idle frames kept",
        {
            let text = String::from_utf8(session(IdleKeep::default())).expect("UTF-8");
            let mut lines: Vec<&str> = text.lines().collect();
            lines.remove(lines.len() - 2);
            check_bounded(lines.join("\n").as_bytes(), 300)
        }
    );
}

#[cfg(feature = "controls")]
mod motion {
    use super::*;

    validation::negative_control!(
        telemetry_bounded,
        "a writer that thins the motion too must fail",
        expected = "motion frames were dropped",
        {
            // One motion frame in 60 left.
            let file = session(IdleKeep::default());
            let text = String::from_utf8(file).expect("UTF-8");
            let mut n = 0;
            let thinned: String = text
                .split_inclusive('\n')
                .filter(|line| {
                    n += usize::from(line.contains("\"quads_computed\":4"));
                    !line.contains("\"quads_computed\":4") || n % 60 == 0
                })
                .collect();
            check_bounded(thinned.as_bytes(), 60)
        }
    );
}

/// Still frames that play, compute, or march a quad that has not landed are not idle: all of them are written.
fn check_busy_kept(marching: bool, edit: impl Fn(&mut FrameRecord)) {
    struct Lines(usize);
    impl Write for Lines {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0 += buf.iter().filter(|b| **b == b'\n').count();
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let now = Instant::now();
    let flush = Flush {
        frames: 60,
        interval: Duration::from_secs(1),
    };
    let mut file = Bounded::start(Lines(0), &header_of_a_session(), flush, IdleKeep(60), now)
        .expect("the header is written");
    for i in 0..100 {
        let mut f = blank(i);
        edit(&mut f);
        file.frame(&f, marching, now).expect("the frame is written");
    }
    let lines = file.finish(&None, &None).expect("the summary").0;
    assert_eq!(lines, 102, "a frame that did something was dropped");
}

#[test]
fn telemetry_bounded_keeps_frames_that_play_or_compute() {
    check_busy_kept(false, |f| f.playhead_dt = -0.125);
    check_busy_kept(false, |f| f.quads_computed = 1);
    check_busy_kept(true, |_| {});
}

validation::negative_control!(
    telemetry_bounded_keeps_frames_that_play_or_compute,
    "an idle session must not have every frame",
    expected = "a frame that did something was dropped",
    check_busy_kept(false, |_| {})
);

/// A pan's last frame reaches the file a second after it, though every frame since was left out.
fn check_flushed(keep_ticking: bool) {
    /// The bytes that a flush has sent on.
    #[derive(Default)]
    struct Sent {
        held: Vec<u8>,
        sent: std::rc::Rc<std::cell::RefCell<String>>,
    }
    impl Write for Sent {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.held.extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            let text = String::from_utf8(std::mem::take(&mut self.held)).expect("UTF-8");
            self.sent.borrow_mut().push_str(&text);
            Ok(())
        }
    }
    let start = Instant::now();
    let at = |i: u64| start + Duration::from_secs(i) / 60;
    let flush = Flush {
        frames: 60,
        interval: Duration::from_secs(1),
    };
    let (sent, writer) = {
        let w = Sent::default();
        (w.sent.clone(), w)
    };
    let mut file = Bounded::start(writer, &header_of_a_session(), flush, IdleKeep(300), start)
        .expect("the header is written");
    for i in 0..=62 {
        let mut f = blank(i);
        f.camera_delta = if i < 2 { 1.0 } else { 0.0 };
        if i < 3 || keep_ticking {
            file.frame(&f, false, at(i)).expect("the frame is taken");
        }
    }
    assert!(
        sent.borrow().contains("\"frame\":1,"),
        "the pan's last frame is still in the writer a second later"
    );
}

#[test]
fn telemetry_bounded_flushes_while_idle() {
    check_flushed(true);
}

validation::negative_control!(
    telemetry_bounded_flushes_while_idle,
    "a writer not told of the frames left out must fail",
    expected = "still in the writer a second later",
    check_flushed(false)
);

/// A recorded frame has every key the frame record names, and reads back as it was.
fn check_fields(edit: impl Fn(String) -> String) {
    let now = Instant::now();
    let flush = Flush {
        frames: 1,
        interval: Duration::from_secs(1),
    };
    let mut frame = filled(0);
    let mut counts = FrameCounts::new(64);
    (0..100).for_each(|n| counts.pixel(n));
    counts.take_into(&mut frame);
    let mut file = Bounded::start(
        Vec::new(),
        &header_of_a_session(),
        flush,
        IdleKeep(300),
        now,
    )
    .expect("the header is written");
    file.frame(&frame, false, now)
        .expect("the frame is written");
    let bytes = file.finish(&None, &None).expect("the summary is written");
    let text = edit(String::from_utf8(bytes).expect("UTF-8"));
    let line = text.lines().nth(1).expect("a frame line");
    let value: serde_json::Value = serde_json::from_str(line).expect("a JSON line");
    for key in [
        "frame_ms",
        "quads_computed",
        "quads_reused",
        "samples",
        "substeps_total",
        "substep_histogram",
        "playhead_dt",
        "camera_delta",
        "tree_depth_max",
        "leaf_count",
        "dmin_nan_unset",
        "dmin_negative_floored",
    ] {
        assert!(!value[key].is_null(), "the frame has no {key}");
    }
    for stage in ["integrate", "reduce", "colour", "upload", "present"] {
        assert!(value["stage_ms"][stage].is_number(), "no time for {stage}");
    }
    let back = read(text.as_bytes()).expect("the file is schema v1");
    assert_eq!(back.frames, [frame], "the frame read back is another");
}

#[test]
fn frame_record_fields() {
    check_fields(|text| text);
}

validation::negative_control!(
    frame_record_fields,
    "a frame without a key must fail",
    expected = "the frame has no camera_delta",
    check_fields(|text| text.replace("\"camera_delta\"", "\"camera\""))
);
