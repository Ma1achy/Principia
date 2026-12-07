//! The loading indicator (`crate::loading`): the brand's mark over a bar that is the job's progress. Each check also
//! runs on an input it must reject (through `rejects`).
//!
//! Pass criteria, written before the runs:
//! - **the frames are the loop**: `frame_at` gives frame `k` at `k * 36 / 288` seconds, the next frame after it, and a
//!   mix within 1e-3 of the part of a frame elapsed, and wraps at 36 s. Control: a mark that stands on its first frame.
//! - **the atlases are the brand's frames on their plates**: each decodes to `COLUMNS * FRAME` by `rows * FRAME`; a
//!   frame's corner pixel is its theme's plate colour within 4 levels; the mark is there (at least 300 pixels of a frame
//!   differ from the plate by 24 levels or more) in frames 0, 143 and the last; the two themes' atlases differ.
//!   Control: the dark atlas read against the light theme's plate.
//! - **the bar is the job's progress**: its fill is `fraction` of its track within 1e-4 points at 0, 0.25 and 1, starts
//!   where the track does, and a fraction outside 0..=1 is clamped. Control: a bar that does not follow the fraction.
//! - **it is drawn from the job**: a frame run before `DELAY` draws no mark; one run after it draws both mixed
//!   frames and a fill of the fraction asked, half the bar at 0.5. Control: the job asked about at another fraction.
//! - **a job that has counted nothing shows no bar**: `fraction` is none for no job and for none done, and done over
//!   total once a sample is counted. Control: a fraction that reports 0 for none done.
//! - **the engine side's progress reaches the app**: the real side reports the field service's samples done over the
//!   samples it marches while a job runs, never more done than total, ending at total, and nothing when idle. Control:
//!   a side with no job, which reports nothing mid-job.

use eframe::egui::epaint::Shape;
use eframe::egui::{self, pos2, vec2, Rect};

use super::support::rejects;
use crate::loading::{
    bar_rects, decode, finished, fraction, frame_at, show, theme, Theme, BAR, BAR_HEIGHT, COLUMNS,
    DARK, DELAY, FRAME, FRAMES, LIGHT, LOOP_SECONDS,
};

fn rows() -> usize {
    FRAMES.div_ceil(COLUMNS)
}

fn check_frames(frame_of: impl Fn(f64) -> (usize, usize, f32)) {
    let frame_seconds = LOOP_SECONDS / FRAMES as f64;
    for k in [0, 1, 40, 143, 287] {
        let (frame, next, mix) = frame_of(k as f64 * frame_seconds);
        assert_eq!(frame, k, "the frame at its own moment");
        assert_eq!(next, (k + 1) % FRAMES, "the next frame");
        assert!(
            mix.abs() < 1e-3,
            "the mix at the frame's own moment is {mix}"
        );
    }
    let (frame, next, mix) = frame_of(10.25 * frame_seconds);
    assert_eq!((frame, next), (10, 11), "a quarter into frame 10");
    assert!((mix - 0.25).abs() < 1e-3, "the mix a quarter in is {mix}");
    assert_eq!(frame_of(LOOP_SECONDS).0, 0, "the loop wraps at its length");
    assert_eq!(
        frame_of(2.0 * LOOP_SECONDS + 1.1).0,
        frame_of(1.1).0,
        "and again"
    );
}

#[test]
fn the_frames_are_the_loop() {
    check_frames(frame_at);
    rejects("a mark that stands on its first frame", || {
        check_frames(|_| (0, 1, 0.0))
    });
}

fn pixel(image: &egui::ColorImage, frame: usize, x: usize, y: usize) -> [u8; 3] {
    let at = (frame / COLUMNS * FRAME + y) * image.size[0] + frame % COLUMNS * FRAME + x;
    let [r, g, b, _] = image.pixels[at].to_array();
    [r, g, b]
}

fn off(a: [u8; 3], b: [u8; 3]) -> i32 {
    a.iter()
        .zip(b)
        .map(|(&x, y)| (i32::from(x) - i32::from(y)).abs())
        .max()
        .expect("three channels")
}

fn check_atlas(dark: bool, plate_of: &Theme) {
    let image = decode(theme(dark).atlas);
    assert_eq!(
        image.size,
        [COLUMNS * FRAME, rows() * FRAME],
        "the atlas's size"
    );
    for frame in [0, 143, FRAMES - 1] {
        assert!(
            off(pixel(&image, frame, 0, 0), plate_of.plate) <= 4,
            "the corner of frame {frame} is not the plate"
        );
        let mark = (0..FRAME * FRAME)
            .filter(|i| off(pixel(&image, frame, i % FRAME, i / FRAME), plate_of.plate) >= 24)
            .count();
        assert!(
            mark >= 300,
            "frame {frame} holds the mark in {mark} pixels, fewer than 300"
        );
    }
}

#[test]
fn the_atlases_are_the_brands_frames_on_their_plates() {
    check_atlas(true, &DARK);
    check_atlas(false, &LIGHT);
    assert_ne!(DARK.atlas, LIGHT.atlas, "the two themes share one atlas");
    rejects("the dark atlas against the light plate", || {
        check_atlas(true, &LIGHT)
    });
}

fn check_bar(fraction_of: impl Fn(f64) -> f64) {
    for fraction in [0.0, 0.25, 1.0] {
        let (track, fill) = bar_rects(pos2(10.0, 20.0), BAR, fraction_of(fraction));
        assert!(
            (fill.width() - fraction as f32 * track.width()).abs() < 1e-4,
            "the fill at {fraction} is {}",
            fill.width()
        );
        assert_eq!(fill.min, track.min, "the fill starts where the track does");
    }
    let (track, over) = bar_rects(pos2(0.0, 0.0), BAR, 7.0);
    assert!(
        (over.width() - track.width()).abs() < 1e-4,
        "a fraction above 1 is clamped"
    );
    let (_, under) = bar_rects(pos2(0.0, 0.0), BAR, -3.0);
    assert_eq!(under.width(), 0.0, "a fraction below 0 is clamped");
}

#[test]
fn the_bar_is_the_jobs_progress() {
    check_bar(|fraction| fraction);
    rejects("a bar that does not follow the fraction", || {
        check_bar(|_| 0.6)
    });
}

/// The shapes of one frame at `now`, the job asked about with `fraction`.
fn drawn(ctx: &egui::Context, now: f64, fraction: Option<f64>) -> Vec<Shape> {
    let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
    let input = egui::RawInput {
        time: Some(now),
        screen_rect: Some(screen),
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| {
        show(ui.ctx(), screen, "test", "Field", fraction)
    });
    output.textures_delta.clear();
    output
        .shapes
        .into_iter()
        .map(|clipped| clipped.shape)
        .collect()
}

fn check_drawn(asked: f64) {
    let ctx = egui::Context::default();
    finished(&ctx, "test");
    let marks = |shapes: &[Shape]| {
        shapes
            .iter()
            .filter(|s| matches!(s, Shape::Mesh(_)))
            .count()
    };
    assert_eq!(
        marks(&drawn(&ctx, 1.0, Some(0.5))),
        0,
        "the mark shows before the delay"
    );
    // A new area is laid out hidden on its first frame; the second shows it.
    drawn(&ctx, 1.0 + DELAY + 0.1, Some(asked));
    let after = drawn(&ctx, 1.0 + DELAY + 0.12, Some(asked));
    assert_eq!(marks(&after), 2, "the mixed frames are not both drawn");
    assert!(
        after.iter().any(|s| matches!(s, Shape::Rect(r)
            if (r.rect.width() - 0.5 * BAR).abs() < 1e-3 && r.rect.height() == BAR_HEIGHT)),
        "no fill of half the bar is drawn"
    );
}

#[test]
fn the_indicator_is_drawn_from_the_job_after_the_delay() {
    check_drawn(0.5);
    rejects("the job asked about at another fraction", || {
        check_drawn(0.9)
    });
}

fn check_fraction(at_zero: impl Fn(Option<(u64, u64)>) -> Option<f64>) {
    assert_eq!(at_zero(None), None, "a job that is not there has a bar");
    assert_eq!(
        at_zero(Some((0, 96))),
        None,
        "a job that has counted nothing has a bar"
    );
    assert_eq!(fraction(Some((48, 96))), Some(0.5));
    assert_eq!(fraction(Some((96, 96))), Some(1.0));
}

#[test]
fn a_job_that_has_counted_nothing_shows_no_bar() {
    check_fraction(fraction);
    rejects("a bar held at nought", || {
        check_fraction(|p| p.map(|(d, t)| d as f64 / t as f64))
    });
}
