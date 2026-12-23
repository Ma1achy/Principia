//! An app that keeps drawing never has more than one frame over [`MOST`] unfinished, and is drawn on as they finish; and
//! nothing in the crate asks egui for a frame but the pace.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use eframe::egui::{self, ViewportId};

use super::support::{headless, mock_app, rejects_with};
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
    rejects_with("frames nobody counts", "the GPU behind", || {
        check_held(false)
    });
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
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| ask(ui.ctx()));
            out.textures_delta.clear();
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
    rejects_with("frames asked of egui directly", "frames unfinished", || {
        check_bounded(egui::Context::request_repaint);
    });
}

/// The calls that ask egui for a frame, in the crate's own source.
const ASKS: [&str; 4] = [
    ".request_repaint",
    "Context::request_repaint",
    "Spinner::new",
    ".spinner()",
];

fn sources(dir: &Path, out: &mut Vec<(PathBuf, String)>) {
    for entry in std::fs::read_dir(dir).expect("the crate's source") {
        let path = entry.expect("an entry").path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            let text = std::fs::read_to_string(&path).expect("a source file");
            out.push((path, text));
        }
    }
}

fn check_only_the_pace_asks(files: &[(PathBuf, String)]) {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut around = Vec::new();
    for (path, text) in files {
        if *path == src.join("pace.rs") || path.starts_with(src.join("tests")) {
            continue;
        }
        for (i, line) in text.lines().enumerate() {
            let code = line.split("//").next().unwrap_or_default();
            if ASKS.iter().any(|ask| code.contains(ask)) {
                around.push(format!("{}:{}", path.display(), i + 1));
            }
        }
    }
    assert!(
        around.is_empty(),
        "frames asked around the pace: {around:?}"
    );
}

#[test]
fn nothing_asks_for_a_frame_around_the_pace() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    sources(&src, &mut files);
    assert!(files.iter().any(|(path, _)| *path == src.join("app.rs")));
    check_only_the_pace_asks(&files);
    for ask in [
        "ctx.request_repaint();",
        "ui.ctx().request_repaint_after(d);",
        "ui.add(egui::Spinner::new());",
    ] {
        let mut broken = files.clone();
        broken.push((src.join("windows/new.rs"), ask.to_owned()));
        rejects_with(ask, "windows/new.rs", || check_only_the_pace_asks(&broken));
    }
}
