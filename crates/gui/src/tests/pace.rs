//! A page on a slow GPU never has more than [`MOST`] frames counted unfinished, whoever asks for the next one, is drawn on
//! as they finish, and loses no input to the frames held back.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use eframe::egui::{self, pos2, Event, PointerButton, RawInput, ViewportId};

use super::support::rejects_with;
use crate::pace::{Pace, MOST};

const TURNS: usize = 300;

/// What a page did over [`TURNS`] of the display.
struct Page {
    /// The most frames unfinished at once.
    most: usize,
    drawn: usize,
    /// The pointer's places the drawn frames took, in order.
    seen: Vec<f32>,
}

/// Draws as eframe's page does, on a GPU that finishes one frame in every three turns at most: a turn draws if egui asked
/// or `events` brings input, and a frame `hold` refuses is not run and leaves its input to the next. `ask` runs in each
/// frame.
fn page(
    events: impl Fn(usize) -> Vec<Event>,
    ask: impl Fn(&egui::Context),
    hold: impl Fn(&Pace, &mut RawInput) -> bool,
) -> Page {
    let ctx = egui::Context::default();
    let due = Arc::new(AtomicBool::new(true));
    let asked = Arc::clone(&due);
    ctx.set_request_repaint_callback(move |_| asked.store(true, Ordering::SeqCst));
    let pace = Pace::default();
    let mut frames = VecDeque::new();
    let mut kept = RawInput::default();
    let (mut most, mut drawn, mut seen) = (0, 0, Vec::new());
    for turn in 0..TURNS {
        let came = events(turn);
        let wanted = !came.is_empty();
        kept.events.extend(came);
        if due.swap(false, Ordering::SeqCst) || wanted {
            let mut raw = kept.take();
            raw.viewports.entry(ViewportId::ROOT).or_default().occluded = Some(false);
            if hold(&pace, &mut raw) {
                assert_eq!(raw.viewport().occluded, Some(true), "eframe would draw");
                let _ = ctx.run_logic(&raw, |_| {});
                kept.append(raw);
            } else {
                frames.push_back(pace.begin(&ctx));
                let mut out = ctx.run_ui(raw, |ui| {
                    ui.input(|i| {
                        seen.extend(i.events.iter().filter_map(|e| match e {
                            Event::PointerMoved(at) => Some(at.x),
                            _ => None,
                        }));
                    });
                    ask(ui.ctx());
                });
                out.textures_delta.clear();
                drawn += 1;
            }
        }
        most = most.max(frames.len());
        if turn % 3 == 2 {
            if let Some(finished) = frames.pop_front() {
                finished();
            }
        }
    }
    Page { most, drawn, seen }
}

fn moves(turn: usize) -> Vec<Event> {
    vec![Event::PointerMoved(pos2(turn as f32, 0.0))]
}

fn check_bounded(
    events: impl Fn(usize) -> Vec<Event>,
    ask: impl Fn(&egui::Context),
    hold: impl Fn(&Pace, &mut RawInput) -> bool,
) -> Page {
    let page = page(events, ask, hold);
    assert!(page.most <= MOST, "{} frames unfinished", page.most);
    assert!(
        page.drawn >= TURNS / 3,
        "{} frames drawn: stopped",
        page.drawn
    );
    page
}

#[test]
fn frames_never_queue_up_behind_a_slow_gpu() {
    check_bounded(|_| Vec::new(), egui::Context::request_repaint, Pace::hold);
    rejects_with("a page with no pace", "frames unfinished", || {
        check_bounded(|_| Vec::new(), egui::Context::request_repaint, |_, _| false);
    });
}

#[test]
fn a_moving_pointer_queues_no_frames_and_loses_no_move() {
    let page = check_bounded(moves, |_| {}, Pace::hold);
    check_every_move(&page.seen);
    rejects_with("a page with no pace", "frames unfinished", || {
        check_bounded(moves, |_| {}, |_, _| false);
    });
    rejects_with("moves dropped", "a move was lost", || {
        check_every_move(&page.seen.iter().copied().step_by(2).collect::<Vec<_>>());
    });
}

fn check_every_move(seen: &[f32]) {
    let sent: Vec<f32> = (0..seen.len()).map(|turn| turn as f32).collect();
    // The last few wait for a frame when the run ends.
    assert!(seen.len() + 6 >= TURNS && seen == sent, "a move was lost");
}

/// A press must run its frame inside the browser's event, however far behind the GPU is.
fn check_press_runs(hold: impl Fn(&Pace, &mut RawInput) -> bool) {
    let ctx = egui::Context::default();
    let pace = Pace::default();
    for _ in 0..MOST {
        drop(pace.begin(&ctx));
    }
    let mut raw = RawInput::default();
    raw.events.extend(moves(0));
    assert!(pace.hold(&mut raw), "drawn with the GPU behind");
    raw.events.push(Event::PointerButton {
        pos: pos2(0.0, 0.0),
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Default::default(),
    });
    assert!(!hold(&pace, &mut raw), "a press was held back");
}

#[test]
fn a_press_is_never_held_back() {
    check_press_runs(Pace::hold);
    rejects_with("a press held", "a press was held back", || {
        check_press_runs(|_, _| true);
    });
}
