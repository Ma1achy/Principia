//! The engine's log through Load, Undo and Redo: the app reads the undo depth for F3's fill, and a snapshot hands over
//! the engine's log, so the entries of those reads must still reach the console.
//!
//! Pass criteria, written before the runs (the mock engine):
//! - `load_logs_its_set_fields`: loading a link adds exactly 17 `SetField` lines to the console, one for each field of
//!   the load's entry (16) and the hover's "(no history)" line. Control: the entries held by the depth reads dropped.
//! - `undo_logs_an_open_drag_once`: an Undo while a drag's entry is open logs the drag's one line exactly once.
//!   Control: the same with the held entries dropped.

use engine::contract::interface::EngineInterface;
use engine::contract::set_field::{Edit, SetField, SimField};

use super::support::{headless, mock_app, rejects_with};
use crate::app::App;
use crate::headless::Headless;
use crate::share::Sidecar;
use crate::side::{EngineSide, MockSide};

fn settle(h: &mut Headless, app: &mut App<MockSide>) {
    for _ in 0..3 {
        let _ = h.frame(app, Vec::new());
    }
}

fn set_field_lines(app: &App<MockSide>) -> usize {
    app.console()
        .iter()
        .filter(|e| e.message.starts_with("SetField"))
        .count()
}

/// The `SetField` lines a load of the mock's own view adds, `drop` losing what the depth reads held.
fn load_lines(drop: bool) -> usize {
    let (mut app, mut h) = (mock_app(), headless());
    settle(&mut h, &mut app);
    let snapshot = app.snapshot().clone();
    let link = Sidecar::of(&snapshot.sim, &snapshot.render, app.view.f3_fill)
        .link()
        .expect("a link");
    let before = set_field_lines(&app);
    app.load(&link).expect("loaded");
    if drop {
        app.held_log.clear();
    }
    settle(&mut h, &mut app);
    set_field_lines(&app) - before
}

#[test]
fn load_logs_its_set_fields() {
    assert_eq!(load_lines(false), 17, "the load's lines in the console");
    rejects_with(
        "the depth read's entries dropped",
        "the load's lines in the console",
        || assert_eq!(load_lines(true), 17, "the load's lines in the console"),
    );
}

/// The lines naming `z0` an Undo adds while a drag of z₀ is open, `drop` losing what the depth reads held.
fn drag_lines(drop: bool) -> usize {
    let (mut app, mut h) = (mock_app(), headless());
    settle(&mut h, &mut app);
    let z0 = |app: &App<MockSide>| {
        app.console()
            .iter()
            .filter(|e| e.message.starts_with("SetField") && e.message.contains("z0"))
            .count()
    };
    let before = z0(&app);
    let mut plane = app.snapshot().sim.plane.z0;
    plane[0] += 0.25;
    let key = app.fresh_key();
    app.side().engine().set_field_under(
        SetField {
            edit: Edit::Sim(SimField::Z0(plane)),
            no_history: false,
        },
        key,
    );
    app.undo();
    if drop {
        app.held_log.clear();
    }
    settle(&mut h, &mut app);
    z0(&app) - before
}

#[test]
fn undo_logs_an_open_drag_once() {
    assert_eq!(drag_lines(false), 1, "the drag's line in the console");
    rejects_with(
        "the depth read's entries dropped",
        "the drag's line in the console",
        || assert_eq!(drag_lines(true), 1, "the drag's line in the console"),
    );
}
