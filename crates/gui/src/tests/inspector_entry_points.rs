//! The Inspector's two ways into the engine (render_gui_spec §G8; trajectory_viewing §1): opening it on a pinned atlas
//! pixel integrates the picked IC through `computeIC` once, and an edit in pane 1 re-integrates through
//! `computeICState` once, when the edit is over; each asks once for the CPU / GPU comparison of the orbit it gives
//! (trajectory_viewing §5), and nothing else on the engine side is called for either.
//!
//! Pass criterion, written before the run: after a click pins a pixel, opening the Inspector counts one `inspect_ic`
//! and one `compare`, no `inspect_state` and no `compute_ic`; a drag of body 1's disc across several frames then
//! counts one `inspect_state` and one `compare`, no `inspect_ic` and no `compute_ic`, and moves the window's orbit. Control: the count after a
//! second drag fails the once check.

use std::sync::Arc;

use eframe::egui::{self, Event, Modifiers};
use engine::contract::canvas::Canvas;
use engine::contract::interface::EngineInterface;
use engine::contract::profile::Trace;
use engine::contract::sample::Sample;
use engine::contract::set_field::{Edit, SetField, SimField};
use engine::contract::sim_config::{Horizon, Latent, SimConfig};
use engine::contract::view_ui::Window;
use engine::inspector::ic_edit::PlainIc;
use engine::inspector::readouts::Orbit;

use super::support::{headless, rejects, rejects_with};
use crate::app::App;
use crate::capture::{FORMAT, PIXELS_PER_POINT};
use crate::clock::TimeSource;
use crate::headless::Headless;
use crate::layout::{Layout, Placement};
use crate::mock::MockEngine;
use crate::side::{EngineSide, FigureView, MockSide};
use crate::windows::inspector::{self, pane_ic};

/// The calls the Inspector can make, counted.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Calls {
    inspect_ic: usize,
    inspect_state: usize,
    compute_ic: usize,
    compare: usize,
}

/// The mock's engine side, the calls into the engine counted.
struct Counting {
    inner: MockSide,
    calls: Calls,
}

impl EngineSide for Counting {
    type Engine = MockEngine;
    fn engine(&mut self) -> &mut MockEngine {
        self.inner.engine()
    }
    fn is_mock(&self) -> bool {
        self.inner.is_mock()
    }
    fn canvas(&self) -> Option<Arc<dyn Canvas>> {
        self.inner.canvas()
    }
    fn figure(&self, placement: Placement) -> Option<Arc<dyn Canvas>> {
        self.inner.figure(placement)
    }
    fn fit(&mut self, k: Option<f64>) {
        self.inner.fit(k);
    }
    fn figure_view(&mut self, view: FigureView) {
        self.inner.figure_view(view);
    }
    fn show_span(&mut self, span: [f64; 4]) {
        self.inner.show_span(span);
    }
    fn time_source(&mut self) -> Option<&mut dyn TimeSource> {
        self.inner.time_source()
    }
    fn trace(&self) -> Option<&Trace> {
        self.inner.trace()
    }
    fn stain_content(&self) -> Option<crate::stain::Content> {
        self.inner.stain_content()
    }
    fn preview(&self) -> Option<Arc<dyn Canvas>> {
        self.inner.preview()
    }
    fn recompile(&mut self) {
        self.inner.recompile();
    }
    fn compute_ic(&mut self, ic: &Latent, at: [f64; 2]) -> Option<Sample> {
        self.calls.compute_ic += 1;
        self.inner.compute_ic(ic, at)
    }
    fn inspect_ic(&mut self, sim: &SimConfig, z: &Latent) -> Option<Orbit> {
        self.calls.inspect_ic += 1;
        self.inner.inspect_ic(sim, z)
    }
    fn inspect_state(
        &mut self,
        sim: &SimConfig,
        ic: &PlainIc,
    ) -> Option<engine::inspector::routing::Routed> {
        self.calls.inspect_state += 1;
        self.inner.inspect_state(sim, ic)
    }
    fn compare(&mut self, _key: engine::inspector::gpu_trace::TraceKey) -> bool {
        self.calls.compare += 1;
        true
    }
}

fn settle(h: &mut Headless, app: &mut App<Counting>) {
    for _ in 0..8 {
        let _ = h.frame(app, Vec::new());
    }
}

fn button(pos: egui::Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

/// A primary drag from `a` to `b` over several frames, then the frames settle.
fn drag(h: &mut Headless, app: &mut App<Counting>, a: egui::Pos2, b: egui::Pos2) {
    let mut frames = vec![vec![Event::PointerMoved(a)], vec![button(a, true)]];
    for k in 1..=4 {
        frames.push(vec![Event::PointerMoved(a + (b - a) * (k as f32 / 4.0))]);
    }
    frames.push(vec![button(b, false)]);
    for events in frames {
        let _ = h.frame(app, events);
    }
    settle(h, app);
}

/// A drag of body 1's disc in pane 1 to a point beside it.
fn drag_body(h: &mut Headless, app: &mut App<Counting>) {
    let rect = app
        .keyboard
        .place_of(inspector::PANE_IDS[0].0)
        .expect("pane 1 placed")
        .rect;
    let ic = app.windows.inspector.ic.expect("an IC");
    let canvas = pane_ic::canvas_of(rect, &ic);
    let a = canvas.to(ic.r[0]);
    drag(h, app, a, a + egui::vec2(16.0, -10.0));
}

#[test]
fn edit_calls_compute_ic_state_once() {
    let side = Counting {
        inner: MockSide::new(MockEngine::new(), None),
        calls: Calls::default(),
    };
    let mut app = App::new(side, FORMAT);
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    // A click on an atlas pixel pins it.
    let field = Layout::new(h.screen(), PIXELS_PER_POINT).field;
    let pixel = egui::pos2(
        field.min.x + 0.57 * field.width(),
        field.max.y - 0.55 * field.height(),
    );
    for events in crate::capture::click(pixel) {
        let _ = h.frame(&mut app, events);
    }
    settle(&mut h, &mut app);
    assert!(app.trajectory.pin.is_some(), "the click pinned nothing");
    app.side().calls = Calls::default();
    let ctx = h.ctx.clone();
    app.open_window(&ctx, Window::Inspector, None);
    settle(&mut h, &mut app);
    assert_eq!(
        app.side().calls,
        Calls {
            inspect_ic: 1,
            compare: 1,
            ..Calls::default()
        },
        "opening on the pin"
    );
    let opened = app.windows.inspector.orbit.clone().expect("an orbit");
    app.side().calls = Calls::default();
    drag_body(&mut h, &mut app);
    let once = |calls: Calls| {
        assert_eq!(
            calls,
            Calls {
                inspect_state: 1,
                compare: 1,
                ..Calls::default()
            },
            "the drag of a body"
        )
    };
    let calls = app.side().calls;
    once(calls);
    let edited = app.windows.inspector.orbit.clone().expect("an orbit");
    assert_ne!(edited.bodies, opened.bodies, "the drag left the orbit");
    drag_body(&mut h, &mut app);
    let twice = app.side().calls;
    rejects("two drags", || once(twice));
}

/// The Trajectory panel's comparison under `policy`: hovering the figure asks for none, pinning a pixel asks for one,
/// and frames on the pin ask for no more.
///
/// Pass criterion, written before the run: with the app's own policy, a hover across the figure counts no `compare`
/// and a held trajectory under the cursor is shown; a click that pins counts one, and settling frames keep it at one.
/// Control: a policy that runs it on hover.
fn check_pin_compares(policy: fn(engine::inspector::gpu_trace::Host) -> bool) {
    let _ = pinned(policy);
}

/// The app with the trajectory pinned under `policy`, its one `compare` counted.
fn pinned(policy: fn(engine::inspector::gpu_trace::Host) -> bool) -> (Headless, App<Counting>) {
    let side = Counting {
        inner: MockSide::new(MockEngine::new(), None),
        calls: Calls::default(),
    };
    let mut app = App::new(side, FORMAT);
    app.precision_hosts = policy;
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    let field = Layout::new(h.screen(), PIXELS_PER_POINT).field;
    let at = |u: f32, v: f32| {
        egui::pos2(
            field.min.x + u * field.width(),
            field.max.y - v * field.height(),
        )
    };
    for k in 0..6 {
        let _ = h.frame(
            &mut app,
            vec![Event::PointerMoved(at(0.3 + 0.05 * k as f32, 0.5))],
        );
    }
    settle(&mut h, &mut app);
    assert!(app.trajectory.last.is_some(), "the hover showed nothing");
    assert_eq!(
        app.side().calls.compare,
        0,
        "the panel ran it while following the cursor"
    );
    for events in crate::capture::click(at(0.57, 0.55)) {
        let _ = h.frame(&mut app, events);
    }
    settle(&mut h, &mut app);
    assert!(app.trajectory.pin.is_some(), "the click pinned nothing");
    settle(&mut h, &mut app);
    assert_eq!(app.side().calls.compare, 1, "the pin");
    (h, app)
}

/// Pass criterion, written before the run: with the pin held, an edit of the sim key (the horizon) asks for the pin's
/// comparison again, so the panel never shows a reading of the key before. Control: an edit that leaves the key as it
/// was (the playhead) asks for none.
fn check_pin_follows_key(edit: SetField) {
    let (mut h, mut app) = pinned(engine::inspector::gpu_trace::runs_for);
    app.side().engine().set_field(edit);
    settle(&mut h, &mut app);
    assert!(app.trajectory.pin.is_some(), "the edit dropped the pin");
    assert_eq!(
        app.side().calls.compare,
        2,
        "the pin's comparison was not asked for again under the new key"
    );
}

#[test]
fn pinned_trajectory_compares_again_under_a_new_key() {
    check_pin_follows_key(SetField {
        edit: Edit::Sim(SimField::Horizon(Horizon::at(5.0))),
        no_history: false,
    });
}

#[test]
fn pinned_trajectory_compares_again_under_a_new_key_control() {
    rejects_with(
        "an edit that leaves the key as it was",
        "not asked for again",
        || check_pin_follows_key(crate::tests::support::playhead(2.0, true)),
    );
}

/// Pass criterion, written before the run: with a pin's reading shown and the Inspector then opened, `change` (a
/// re-pin at another pixel, or a horizon edit) leaves the panel no reading, so it never shows one of another IC or
/// another key. Control: no change, which keeps the reading.
fn check_open_drops_stale(change: fn(&mut App<Counting>)) {
    let (mut h, mut app) = pinned(engine::inspector::gpu_trace::runs_for);
    assert!(
        app.trajectory.precision_for.is_some(),
        "the pin asked for nothing"
    );
    app.trajectory.precision = Some(Err("the first pin's reading".to_owned()));
    let ctx = h.ctx.clone();
    app.open_window(&ctx, Window::Inspector, None);
    settle(&mut h, &mut app);
    change(&mut app);
    settle(&mut h, &mut app);
    assert!(app.trajectory.pin.is_some(), "the change dropped the pin");
    assert_eq!(
        app.trajectory.precision, None,
        "the panel still shows a reading of another pin or key"
    );
}

#[test]
fn pinned_trajectory_drops_a_reading_on_a_repin_with_the_inspector_open() {
    check_open_drops_stale(|app| app.pin_at([0.2, 0.3]));
}

#[test]
fn pinned_trajectory_drops_a_reading_on_a_new_key_with_the_inspector_open() {
    check_open_drops_stale(|app| {
        app.side().engine().set_field(SetField {
            edit: Edit::Sim(SimField::Horizon(Horizon::at(5.0))),
            no_history: false,
        })
    });
}

#[test]
fn pinned_trajectory_drops_a_reading_with_the_inspector_open_control() {
    rejects_with("no change of pin or key", "still shows a reading", || {
        check_open_drops_stale(|_| {})
    });
}

#[test]
fn pinned_trajectory_compares_once() {
    check_pin_compares(engine::inspector::gpu_trace::runs_for);
}

#[test]
fn pinned_trajectory_compares_once_control() {
    rejects_with(
        "a policy that runs it on hover",
        "while following the cursor",
        || check_pin_compares(|_| true),
    );
}
