//! What a node needs, read from its source, in the window: the inspector says what the selected node needs from the
//! run and, where the run lacks any of it, what is missing and why the node shows the invalid treatment instead, a
//! built-in and a custom alike; and the window writes a node's hidden measured range from the run's records, for a
//! node that needs one and no other. Each check also runs with the code under test broken, through `rejects`.
//!
//! Pass criteria, written before the runs (the real side over the zero view's 4 × 4 CPU records, which hold no FTLE
//! and no ensemble):
//! - `inspector`: Outcome × FTLE's lightness, selected, shows a "Needs from the run:" line naming the FTLE and a measured
//!   range, the FTLE's missing note in `Lack::says`'s words with why the node shows the invalid treatment, and that its
//!   range has no sample of ftle to measure; a custom colour reading the ensemble's spread shows the spread's missing
//!   note; Outcome × FTLE, which checks the FTLE, draws every pixel in the invalid treatment's `#141418` (control: a
//!   constant colour); the outcome palette, selected, shows no missing note. Controls: the lacks dropped; the needs not listed.
//! - `range`: with the `t_end_step` view as colour and a custom combiner whose `u_range` is a plain `vec2` it reads, the
//!   view holds `u_range` at the records' measured range of `t_end_step` (not its default), the combiner holds its own
//!   default, the undo depth is the graph's setting's alone, and the inspector of the view shows the range written.
//!   Controls: no range written; the range written by the uniform's name into every node declaring one; the range also
//!   set as a param through the history.

use engine::contract::render_state::{NodeId, NodeKind, Occupant, StainGraph};
use engine::contract::set_field::{Edit, RenderField, SetField};
use engine::contract::stain::assembled::node_source;
use engine::field::{Cpu, FieldBackend};

use super::mock_stain_preview::{depth, graph, on_stain, select};
use super::real_stain_drawn::plain_in;
use super::support::{frame_texts, rejects};
use crate::app::App;
use crate::capture::render_frame_on;
use crate::cli::real::open_capture;
use crate::headless::Headless;
use crate::real::{capture_view, RangesBroken, RealCanvas};
use crate::side::{EngineSide, RealSide};
use crate::stain::needs::{Broken, BROKEN};

const SIZE: [usize; 2] = [4, 4];

const FTLE_MISSING: &str =
    "Missing · needs the FTLE, which this run does not compute: reads as NaN here";

const SPREAD_MISSING: &str =
    "Missing · needs the ensemble's spread, which a run with no ensemble does not have: reads as NaN here";

const CONSTANT: &str = "fn colour(ctx: Ctx) -> vec3<f32> { return vec3<f32>(0.5); }\n";

/// The invalid treatment's colour, 8-bit sRGB: `#141418`.
const INVALID: [u8; 3] = [0x14, 0x14, 0x18];

/// Asserts that every pixel of `canvas`'s plain draw of `g` is the invalid treatment's `#141418`.
fn check_invalid(canvas: &RealCanvas, g: StainGraph) {
    let rgba = plain_in(canvas, SIZE, g);
    assert!(!rgba.is_empty(), "a draw");
    for px in rgba.chunks(4) {
        assert_eq!(
            px[..3],
            INVALID,
            "a pixel of a node that checks what the run lacks"
        );
    }
}

const SPREAD: &str =
    "fn colour(ctx: Ctx) -> vec3<f32> { return vec3<f32>(ctx.sample.ensemble_spread); }\n";

const READS_RANGE: &str = "// @uniform u_range: vec2<f32> = (0.25, 0.75)
fn combine(ctx: Ctx) -> vec3<f32> {
    return ctx.inputs[0].xyz * (uniforms.u_range.x + uniforms.u_range.y);
}
";

fn app() -> (App<RealSide>, Headless, std::sync::Arc<RealCanvas>) {
    let (side, canvas) = open_capture(&Cpu, SIZE, None).expect("the real side");
    let (app, h) = on_stain(App::new(side, crate::capture::FORMAT));
    (app, h, canvas)
}

/// Sets the graph `g` and draws it, once compiled and its nodes read: the undo depth the setting left.
fn show(app: &mut App<RealSide>, h: &mut Headless, canvas: &RealCanvas, g: StainGraph) -> u32 {
    app.set_field(SetField {
        edit: Edit::Render(RenderField::StainGraph(g)),
        no_history: false,
    });
    // The snapshot the depth is read from is taken at a frame; a frame paints nothing, so nothing is written yet.
    let _ = h.frame(app, Vec::new());
    let set = depth(app);
    app.side().recompile();
    app.side().wait_for_stain();
    let _ = render_frame_on(canvas, app, h);
    canvas.wait();
    let _ = render_frame_on(canvas, app, h);
    let _ = h.frame(app, Vec::new());
    set
}

fn node(g: &StainGraph, kind: NodeKind) -> NodeId {
    g.nodes().find(|n| n.kind == kind).expect("the node").id
}

/// The node of `g` holding the built-in `name`.
fn built_in(g: &StainGraph, name: &str) -> NodeId {
    let want = Occupant::Named(name.into());
    g.nodes()
        .find(|n| n.occupant == want)
        .unwrap_or_else(|| panic!("no node holds `{name}`"))
        .id
}

fn preset(name: &str) -> StainGraph {
    engine::contract::stain::preset::library()
        .expect("the presets")
        .into_iter()
        .find(|p| p.name == name)
        .unwrap_or_else(|| panic!("no preset `{name}`"))
        .graph
}

/// The inspector's texts with node `id` selected.
fn inspected(app: &mut App<RealSide>, h: &mut Headless, id: NodeId) -> Vec<String> {
    select(app, h, id);
    let _ = h.frame(app, Vec::new());
    frame_texts(h, app)
}

fn check_inspector() {
    let (mut app, mut h, canvas) = app();
    let g = preset("Outcome × FTLE");
    let _ = show(&mut app, &mut h, &canvas, g.clone());
    let texts = inspected(&mut app, &mut h, built_in(&g, "value_ramp"));
    let needs = texts
        .iter()
        .find(|t| t.starts_with("Needs from the run:"))
        .unwrap_or_else(|| panic!("no needs line in {texts:?}"));
    assert!(
        needs.contains("the FTLE") && needs.contains("a measured range"),
        "the lightness's needs: {needs}"
    );
    assert!(
        texts.iter().any(|t| t == FTLE_MISSING),
        "the FTLE's missing note in {texts:?}"
    );
    assert!(
        texts
            .iter()
            .any(|t| t == "Measured range · default: no ftle in this run"),
        "the unmeasured range in {texts:?}"
    );
    let palette = built_in(&g, "outcome_state");
    let texts = inspected(&mut app, &mut h, palette);
    assert!(
        !texts.iter().any(|t| t.starts_with("Missing")),
        "the outcome palette lacks nothing: {texts:?}"
    );
    let custom = engine::presets::view(SPREAD).expect("a view");
    let _ = show(&mut app, &mut h, &canvas, custom.clone());
    let texts = inspected(&mut app, &mut h, node(&custom, NodeKind::Map));
    assert!(
        texts.iter().any(|t| t == SPREAD_MISSING),
        "the spread's missing note in {texts:?}"
    );
    check_invalid(&canvas, g);
    rejects("a node that reads nothing the run lacks", || {
        check_invalid(&canvas, engine::presets::view(CONSTANT).expect("a view"))
    });
}

fn broken(b: Broken, check: impl FnOnce()) {
    BROKEN.with(|c| c.set(b));
    let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(check));
    BROKEN.with(|c| c.set(Broken::Nothing));
    if let Err(e) = out {
        std::panic::resume_unwind(e);
    }
}

#[test]
fn the_inspector_says_what_a_node_needs_and_what_the_run_lacks() {
    check_inspector();
    rejects("the lacks dropped", || {
        broken(Broken::LacksDropped, check_inspector)
    });
    rejects("the needs not listed", || {
        broken(Broken::NeedsDropped, check_inspector)
    });
}

/// The `t_end_step` view into a combiner whose `u_range` is a plain `vec2` it reads, into `OUT`.
pub(super) fn ranged() -> StainGraph {
    let view = Occupant::Named("debug/generated/t_end_step".into());
    let text = node_source(NodeKind::Map, &view)
        .expect("the view's source")
        .expect("a source");
    let mut g = engine::presets::view(&text).expect("a view");
    let view = node(&g, NodeKind::Map);
    let out = node(&g, NodeKind::Out);
    let combiner = g
        .add(NodeKind::Combiner, Occupant::Custom(READS_RANGE.into()))
        .expect("a combiner");
    g.connect(view, combiner, 0).expect("the view feeds it");
    g.connect(combiner, out, 0).expect("it feeds OUT");
    g
}

/// `through_history`: the range also set as a param of the graph, as a write routed through `SetField` would.
fn check_range(ranges: RangesBroken, through_history: bool) {
    let (mut app, mut h, canvas) = app();
    *canvas.ranges_broken.lock().expect("the lock") = ranges;
    let g = ranged();
    let set = show(&mut app, &mut h, &canvas, g.clone());
    let (sim, _) = capture_view();
    let measured = Cpu
        .stored(&sim, SIZE)
        .expect("the records")
        .measured("t_end_step")
        .expect("a range of t_end_step");
    assert_ne!(measured, [0.0, 1.0], "the measured range is its default");
    let colour = node(&g, NodeKind::Map);
    let combiner = node(&g, NodeKind::Combiner);
    if through_history {
        let mut edited = graph(&app).clone();
        edited
            .set_param(colour, "u_range", measured.to_vec())
            .expect("a value of it");
        app.set_field(SetField {
            edit: Edit::Render(RenderField::StainGraph(edited)),
            no_history: false,
        });
        let _ = h.frame(&mut app, Vec::new());
    }
    assert_eq!(depth(&app), set, "the range write added no undo entry");
    assert_eq!(
        canvas.held(colour, "u_range"),
        Some(measured.to_vec()),
        "the view holds the measured range"
    );
    assert_eq!(
        canvas.held(combiner, "u_range"),
        Some(vec![0.25, 0.75]),
        "the combiner holds its own default"
    );
    let texts = inspected(&mut app, &mut h, colour);
    assert!(
        texts
            .iter()
            .any(|t| t.starts_with("Measured range · t_end_step: ")),
        "the range written, in {texts:?}"
    );
    assert_eq!(graph(&app), &g, "the graph is not edited by the write");
}

#[test]
fn the_window_writes_the_measured_range_only_where_a_node_needs_it() {
    check_range(RangesBroken::Nothing, false);
    rejects("no range written", || {
        check_range(RangesBroken::WritesNone, false)
    });
    rejects("the range written by name", || {
        check_range(RangesBroken::ByName, false)
    });
    rejects("the range written through the history", || {
        check_range(RangesBroken::Nothing, true)
    });
}

mod fit_past_console {
    use crate::app::App;
    use crate::capture::{FORMAT, PIXELS_PER_POINT, SIZE};
    use crate::cli::mock::canvas_flagging;
    use crate::headless::Headless;
    use crate::layout::Layout;
    use crate::mock::MockEngine;
    use crate::side::MockSide;
    use eframe::egui::{Event, FullOutput, Key, Modifiers, Rect, Shape};
    use engine::contract::view_ui::{F3Fill, Window};

    type Rig = (App<MockSide>, Headless);

    fn rejects(what: &str, check: impl FnOnce()) {
        let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(check)).is_err();
        assert!(failed, "the control passed: {what}");
    }

    fn rig(fill: F3Fill) -> Rig {
        let canvas = canvas_flagging(None).expect("the mock's device");
        let mut app = App::new(MockSide::new(MockEngine::frozen(), Some(canvas)), FORMAT);
        app.view.f3_fill = fill;
        let mut h = Headless::new(SIZE, PIXELS_PER_POINT);
        settle(&mut h, &mut app);
        (app, h)
    }

    fn settle(h: &mut Headless, app: &mut App<MockSide>) {
        for _ in 0..4 {
            let _ = h.frame(app, Vec::new());
        }
    }

    fn key(key: Key, pressed: bool, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        }
    }

    /// `k` pressed and released, returning the frame of the press: the frame in which it acts.
    fn press(h: &mut Headless, app: &mut App<MockSide>, k: Key) -> FullOutput {
        let out = h.frame(app, vec![key(k, true, Modifiers::NONE)]);
        let _ = h.frame(app, vec![key(k, false, Modifiers::NONE)]);
        out
    }

    /// Opens the console from the keyboard (Shift+Tab to the bottom row's console entry, Enter) and maximises it with M.
    fn open_maximised(h: &mut Headless, app: &mut App<MockSide>) {
        let _ = h.frame(app, vec![key(Key::Tab, true, Modifiers::SHIFT)]);
        let _ = h.frame(app, vec![key(Key::Tab, false, Modifiers::SHIFT)]);
        let _ = press(h, app, Key::Enter);
        settle(h, app);
        assert!(app.is_open(Window::Console), "opened");
        let _ = press(h, app, Key::M);
        settle(h, app);
        assert!(app.windows.console.maximised, "M maximised it");
    }

    /// The rect the figure's paint callback is clipped to in `output`.
    fn figure_clip(output: &FullOutput) -> Rect {
        output
            .shapes
            .iter()
            .find(|s| matches!(s.shape, Shape::Callback(_)))
            .expect("the figure painted")
            .clip_rect
    }

    fn covered(clip: Rect) {
        assert!(clip.height() <= 0.0, "the figure shows: {clip:?}");
    }

    fn layout(h: &Headless, app: &App<MockSide>) -> Layout {
        Layout::with_splits(h.screen(), PIXELS_PER_POINT, &app.splits)
    }

    #[test]
    fn f3_in_fit_draws_the_figure_whole_past_a_maximised_console_and_returns_it_covered() {
        let (mut app, mut h) = rig(F3Fill::Fit);
        open_maximised(&mut h, &mut app);
        covered(figure_clip(&h.frame(&mut app, Vec::new())));

        // F3 hides the layer, the console with it: the figure is Fit's square, whole, in the frame of the key.
        let hidden = figure_clip(&press(&mut h, &mut app, Key::F3));
        let square = layout(&h, &app).fit_rect(PIXELS_PER_POINT);
        assert_eq!(
            hidden, square,
            "hidden in Fit, the figure is Fit's square, unclipped"
        );
        rejects("a figure still clipped by the hidden console", || {
            covered(hidden)
        });
        settle(&mut h, &mut app);
        assert_eq!(
            figure_clip(&h.frame(&mut app, Vec::new())),
            square,
            "it stays whole while hidden"
        );

        // F3 again: the layer returns with the console still maximised; F3 is not its toggle.
        let back = figure_clip(&press(&mut h, &mut app, Key::F3));
        assert!(app.is_open(Window::Console), "still open");
        assert!(app.windows.console.maximised, "F3 left it maximised");
        covered(back);
        rejects("the shown figure in Fit's square", || {
            assert_eq!(back, square)
        });
    }

    #[test]
    fn f3_in_extend_draws_the_window_past_a_maximised_console() {
        let (mut app, mut h) = rig(F3Fill::Extend);
        open_maximised(&mut h, &mut app);
        let hidden = figure_clip(&press(&mut h, &mut app, Key::F3));
        let window = layout(&h, &app).figure_rect(false);
        assert_eq!(
            hidden, window,
            "hidden in Extend, the figure fills the window"
        );
        rejects("a figure clipped to Fit's square in Extend", || {
            assert_eq!(hidden, layout(&h, &app).fit_rect(PIXELS_PER_POINT))
        });
        settle(&mut h, &mut app);
        let back = figure_clip(&press(&mut h, &mut app, Key::F3));
        assert!(app.windows.console.maximised, "F3 left it maximised");
        covered(back);
        rejects("the shown figure in the whole window", || {
            assert_eq!(back, window)
        });
    }
}
