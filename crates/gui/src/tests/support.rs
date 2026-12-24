//! What gui's tests share: the app on the mock or on the real engine's data contract, run headless, and the
//! accessible names of a frame. gui's tests have no route to `negative_control!` (R-187: gui takes no dependency on
//! validation, and `cargo xtask controls` skips it), so each check is also run, in its test, on an input it must
//! reject, through [`rejects`].

use engine::contract::render_state::{Hover, Overlays, Palette, Playhead, RenderState, StainGraph};
use engine::contract::set_field::{Edit, RenderField, SetField};
use engine::contract::sim_config::{
    Chart, Collision, Horizon, Integrator, KernelVariant, Links, Lock, Plane, Quality, SimConfig,
    Slice, SliceFrame, Window, Z_Q3,
};

use eframe::egui::{Key, Modifiers};
use engine::contract::view_ui::KeyMode;

use crate::app::App;
use crate::capture::{PIXELS_PER_POINT, SIZE};
use crate::headless::{Headless, Name};
use crate::mock::MockEngine;
use crate::side::{EngineSide, MockSide, RealSide};

/// Runs frames of Explore until the contour lines are at rest, as they arrive some frames after the picture: for a test
/// that compares two pictures, or that asks whether the app is at rest.
pub fn settle_lines(app: &mut App<RealSide>, h: &mut Headless) {
    let begun = std::time::Instant::now();
    loop {
        let _ = h.frame(app, Vec::new());
        if !app.lines.busy() {
            return;
        }
        assert!(
            begun.elapsed().as_secs() < 60,
            "the lines are never at rest"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// The mock's slice frame, the defaults on its chart `z_α × z_β`: the normal and both targets `z_q3` (gui_state_contract
/// §2).
pub const SLICE_FRAME: SliceFrame = SliceFrame::along(Z_Q3);

/// [`SLICE_FRAME`] under Lean each axis: the frame of a test that means the map the GUI had before Tip as sheet
/// became the default, which keeps its assertions under it.
pub const LEAN_FRAME: SliceFrame = SliceFrame {
    tilt_map: engine::contract::sim_config::TiltMap::Lean,
    ..SLICE_FRAME
};

/// The target format the tests' apps draw on.
pub const FORMAT: wgpu::TextureFormat = crate::capture::FORMAT;

/// The app on a mock with a running clock and no canvas.
pub fn mock_app() -> App<MockSide> {
    App::new(MockSide::new(MockEngine::new(), None), FORMAT)
}

/// The skeleton state with the playhead at `t`.
pub fn state(t: f64) -> (SimConfig, RenderState) {
    let sim = SimConfig {
        chart: Chart {
            window: Window::SQUARE,
            id: Default::default(),
            mapping: Default::default(),
            lz_star: None,
        },
        plane: Plane {
            z0: [0.0; 8],
            q1: [0.0; 8],
            q2: [0.0; 8],
        },
        slice: Slice { frame: SLICE_FRAME },
        lock: Lock {
            locked: false,
            z_locked: [0.0; 8],
        },
        links: Links::defaults(),
        integrator: Integrator::default(),
        kernel_variant: KernelVariant::Physics,
        fast_math: Default::default(),
        horizon: Horizon::at(0.0),
        collision: Collision::default(),
        escape: Default::default(),
        quality: Quality::default(),
    };
    let render = RenderState {
        stain_graph: StainGraph::new(),
        overlays: Overlays::default(),
        palette: Palette {},
        playhead: Playhead { t },
        hover: Hover::default(),
        debug_view: false,
        time_axis: None,
    };
    (sim, render)
}

/// The app on the real engine's data contract, over the skeleton state with `t = 0.0`, and no figure.
pub fn real_app() -> App<RealSide> {
    let (sim, render) = state(0.0);
    App::new(RealSide::new(sim, render), FORMAT)
}

/// A headless context at the capture's size and scale.
pub fn headless() -> Headless {
    Headless::new(SIZE, PIXELS_PER_POINT)
}

/// The names of one more frame of `app` on `headless`.
pub fn names<S: EngineSide>(headless: &mut Headless, app: &mut App<S>) -> Vec<Name> {
    let output = headless.frame(app, Vec::new());
    headless.names(&output)
}

/// Just the names' text.
pub fn texts(names: &[Name]) -> Vec<String> {
    names.iter().map(|n| n.name.clone()).collect()
}

/// The text of the names of one more frame.
pub fn frame_texts<S: EngineSide>(headless: &mut Headless, app: &mut App<S>) -> Vec<String> {
    texts(&names(headless, app))
}

/// A playhead edit.
pub fn playhead(t: f64, no_history: bool) -> SetField {
    SetField {
        edit: Edit::Render(RenderField::Playhead(Playhead { t })),
        no_history,
    }
}

/// Clicks the control named `name`: three frames, at its rect's centre.
pub fn click<S: EngineSide>(headless: &mut Headless, app: &mut App<S>, name: &str) {
    let names = names(headless, app);
    let rect = names
        .iter()
        .find(|n| n.name == name)
        .and_then(|n| n.rect)
        .unwrap_or_else(|| panic!("no `{name}` to click in {:?}", texts(&names)));
    let scale = f64::from(headless.pixels_per_point());
    let centre = eframe::egui::pos2(
        ((rect[0] + rect[2]) / 2.0 / scale) as f32,
        ((rect[1] + rect[3]) / 2.0 / scale) as f32,
    );
    for events in crate::capture::click(centre) {
        let _ = headless.frame(app, events);
    }
}

/// Turns the wheel over the open `menu`, just under its button, until its entry `id` is in view.
pub fn wheel_to<S: EngineSide>(headless: &mut Headless, app: &mut App<S>, menu: &str, id: &str) {
    use eframe::egui::{vec2, Event, Modifiers, MouseWheelUnit, TouchPhase};
    let button = app.keyboard.place_of(menu).expect("the menu's button").rect;
    let over = Event::PointerMoved(button.center_bottom() + vec2(0.0, 40.0));
    let _ = headless.frame(app, vec![over]);
    for _ in 0..200 {
        let place = app.keyboard.place_of(id).expect("the entry is drawn");
        if place.hit.contains_rect(place.rect.shrink(1.0)) {
            // The wheel's glide comes to rest.
            for _ in 0..30 {
                let _ = headless.frame(app, Vec::new());
            }
            return;
        }
        let wheel = Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: vec2(0.0, -20.0),
            phase: TouchPhase::Move,
            modifiers: Modifiers::NONE,
        };
        let _ = headless.frame(app, vec![wheel]);
    }
    panic!("the wheel never brought `{id}` into view");
}

/// Clicks scope `id` where it was last placed: three frames, at its rect's centre.
pub fn click_scope<S: EngineSide>(headless: &mut Headless, app: &mut App<S>, id: &str) {
    let rect = app
        .keyboard
        .place_of(id)
        .unwrap_or_else(|| panic!("no `{id}` placed to click"))
        .rect;
    for events in crate::capture::click(rect.center()) {
        let _ = headless.frame(app, events);
    }
}

/// Opens the dropdown scope `id` by a click, types `text` into its search and picks the first row found by Enter.
pub fn choose<S: EngineSide>(headless: &mut Headless, app: &mut App<S>, id: &str, text: &str) {
    click_scope(headless, app, id);
    // A frame opens it, one places it, one gives its search the keys.
    for _ in 0..2 {
        let _ = headless.frame(app, Vec::new());
    }
    let typed = eframe::egui::Event::Text(text.to_owned());
    let _ = headless.frame(app, vec![typed]);
    press(headless, app, Key::Enter, Modifiers::NONE);
    let _ = headless.frame(app, Vec::new());
}

/// Sets the control the focus is on by the keys alone: Enter flips it, or opens a dropdown, whose next row ↓ and Enter
/// pick, or goes into a number, which → steps.
pub fn step_focused(headless: &mut Headless, app: &mut App<MockSide>) {
    press(headless, app, Key::Enter, Modifiers::NONE);
    if app.stain.drop.is_some() {
        let _ = headless.frame(app, Vec::new());
        press(headless, app, Key::ArrowDown, Modifiers::NONE);
        press(headless, app, Key::Enter, Modifiers::NONE);
    } else if app.view.focus.mode == KeyMode::Interaction {
        press(headless, app, Key::ArrowRight, Modifiers::NONE);
        press(headless, app, Key::Enter, Modifiers::NONE);
    }
    let _ = headless.frame(app, Vec::new());
}

/// Asserts that `check` panics: the check can fail on the input it was given (R-176's control, run in the test).
pub fn rejects(what: &str, check: impl FnOnce()) {
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(check));
    assert!(
        outcome.is_err(),
        "the check passed on {what}, which it must reject"
    );
}

/// As [`rejects`], and the check fails with a message holding `expected`: a control that fails for another reason (a
/// timeout, a missing quad) does not count.
pub fn rejects_with(what: &str, expected: &str, check: impl FnOnce()) {
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(check));
    let Err(payload) = outcome else {
        panic!("the check passed on {what}, which it must reject");
    };
    let message = payload
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| payload.downcast_ref::<&str>().copied())
        .unwrap_or_default();
    assert!(
        message.contains(expected),
        "the check rejected {what} for another reason: {message:?}, not {expected:?}"
    );
}

/// Presses and releases `key` with `modifiers`: two frames.
pub fn press<S: EngineSide>(
    headless: &mut Headless,
    app: &mut App<S>,
    key: eframe::egui::Key,
    modifiers: eframe::egui::Modifiers,
) {
    for events in crate::capture::key(key, modifiers) {
        let _ = headless.frame(app, events);
    }
}

/// `ViewUI`'s focus path, as `&str`s.
pub fn focus<S: EngineSide>(app: &App<S>) -> Vec<&str> {
    app.view.focus.path.iter().map(String::as_str).collect()
}

/// One AccessKit node of a frame: its role, its bounds in points, its numeric value and its text.
#[derive(Clone, Debug)]
pub struct Node {
    /// Its role.
    pub role: eframe::egui::accesskit::Role,
    /// Its bounds, in points.
    pub rect: eframe::egui::Rect,
    /// Its numeric value: a slider's or a drag value's.
    pub value: Option<f64>,
    /// Its label or value text.
    pub text: String,
}

/// The nodes with bounds of one more frame of `app`.
pub fn nodes<S: EngineSide>(headless: &mut Headless, app: &mut App<S>) -> Vec<Node> {
    nodes_of(&headless.frame(app, Vec::new()))
}

/// The nodes with bounds of the frame that drew `output`.
pub fn nodes_of(output: &eframe::egui::FullOutput) -> Vec<Node> {
    let Some(update) = &output.platform_output.accesskit_update else {
        return Vec::new();
    };
    update
        .nodes
        .iter()
        .filter_map(|(_, node)| {
            let b = node.bounds()?;
            Some(Node {
                role: node.role(),
                rect: eframe::egui::Rect::from_min_max(
                    eframe::egui::pos2(b.x0 as f32, b.y0 as f32),
                    eframe::egui::pos2(b.x1 as f32, b.y1 as f32),
                ),
                value: node.numeric_value(),
                text: node.label().or(node.value()).unwrap_or_default().to_owned(),
            })
        })
        .collect()
}

/// The shapes of one more frame of `app`, flattened, in paint order.
pub fn shapes<S: EngineSide>(
    headless: &mut Headless,
    app: &mut App<S>,
) -> Vec<eframe::egui::Shape> {
    let output = headless.frame(app, Vec::new());
    let mut flat = Vec::new();
    fn flatten(shape: &eframe::egui::Shape, out: &mut Vec<eframe::egui::Shape>) {
        match shape {
            eframe::egui::Shape::Vec(v) => v.iter().for_each(|s| flatten(s, out)),
            other => out.push(other.clone()),
        }
    }
    for clipped in &output.shapes {
        flatten(&clipped.shape, &mut flat);
    }
    flat
}

/// The texts painted in one more frame of `app`, in paint order.
pub fn painted<S: EngineSide>(headless: &mut Headless, app: &mut App<S>) -> Vec<String> {
    shapes(headless, app)
        .into_iter()
        .filter_map(|s| match s {
            eframe::egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
            _ => None,
        })
        .collect()
}

/// The texts painted with the pointer resting at `at` for a second of frames, past egui's hover-tip delay: a hover tip
/// is among them.
pub fn hovered_texts<S: EngineSide>(
    headless: &mut Headless,
    app: &mut App<S>,
    at: eframe::egui::Pos2,
) -> Vec<String> {
    let _ = headless.frame(app, vec![eframe::egui::Event::PointerMoved(at)]);
    for _ in 0..8 {
        let _ = headless.frame(app, Vec::new());
    }
    painted(headless, app)
}

/// A key no command binds: the tests press it to turn keyboard navigation on, as any key press does (R-460, R-464 M2),
/// with nothing else happening.
pub const UNBOUND: eframe::egui::Key = eframe::egui::Key::F12;

/// Turns keyboard navigation on, the ring shown where the focus is, by a key press that does nothing else
/// ([`UNBOUND`]): for a test that put the focus somewhere itself, as no user can, so the next Enter acts as from the
/// keyboard rather than only showing the ring (R-460 H1, R-464 M2).
pub fn keys_on<S: EngineSide>(headless: &mut Headless, app: &mut App<S>) {
    press(headless, app, UNBOUND, eframe::egui::Modifiers::NONE);
}
