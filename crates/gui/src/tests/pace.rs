//! An app that keeps drawing never has more than one frame over [`MOST`] unfinished, and is drawn on as they finish.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use eframe::egui::{self, ViewportId};

use super::support::{headless, mock_app, rejects};
use crate::pace::{next_frame, Pace, MOST};

/// The delay the playing app asks its next frame after, with `unfinished` frames, counted or not.
fn delay(unfinished: usize, counted: bool) -> Duration {
    let (mut app, mut h) = (mock_app(), headless());
    h.at_its_pace = true;
    app.view.transport.playing = true;
    let pace = if counted {
        Pace::install(&h.ctx)
    } else {
        Pace::default()
    };
    // The first frames lay the app out, and egui asks for some of its own.
    for _ in 0..10 {
        let _ = h.frame(&mut app, Vec::new());
    }
    for _ in 0..unfinished {
        drop(pace.begin(&h.ctx));
    }
    let out = h.frame(&mut app, Vec::new());
    assert!(app.view.transport.playing, "the transport stopped");
    out.viewport_output[&ViewportId::ROOT].repaint_delay
}

fn check_held(counted: bool) {
    let delay = delay(MOST, counted);
    assert_eq!(
        delay,
        Duration::MAX,
        "a frame asked for with the GPU behind"
    );
}

#[test]
fn a_playing_app_waits_for_a_gpu_that_is_behind() {
    assert!(delay(MOST - 1, true) < Duration::from_secs(1), "stopped");
    check_held(true);
    rejects("frames nobody counts", || check_held(false));
}

/// Draws whenever egui asks, as the page does, on a GPU that finishes one frame in every three draws at most, and
/// returns the most frames unfinished at once. `ask` asks for the next frame from inside each.
fn most_unfinished(ask: impl Fn(&egui::Context)) -> usize {
    let ctx = egui::Context::default();
    let due = Arc::new(AtomicBool::new(true));
    let asked = Arc::clone(&due);
    ctx.set_request_repaint_callback(move |info| {
        assert_eq!(info.delay, Duration::ZERO, "a late frame");
        asked.store(true, Ordering::SeqCst);
    });
    let pace = Pace::install(&ctx);
    let mut frames = VecDeque::new();
    let (mut most, mut drawn) = (0, 0);
    for turn in 0..300 {
        if due.swap(false, Ordering::SeqCst) {
            frames.push_back(pace.begin(&ctx));
            let _ = ctx.run_ui(egui::RawInput::default(), |ui| ask(ui.ctx()));
            drawn += 1;
        }
        most = most.max(frames.len());
        if turn % 3 == 2 {
            if let Some(finished) = frames.pop_front() {
                finished();
            }
        }
    }
    assert!(drawn >= 100, "{drawn} frames drawn: the app stopped");
    most
}

fn check_bounded(ask: impl Fn(&egui::Context)) {
    let most = most_unfinished(ask);
    assert!(most <= MOST + 1, "{most} frames unfinished");
}

#[test]
fn frames_never_queue_up_behind_a_slow_gpu() {
    check_bounded(next_frame);
    rejects("frames asked of egui directly", || {
        check_bounded(egui::Context::request_repaint);
    });
}
