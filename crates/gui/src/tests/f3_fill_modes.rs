//! `f3_fill_modes` (REQ-GUI-229; R-468; render_gui_spec §G1, §G2): View's row F3 fills by: Extend / Fit, reached from
//! the keyboard, Extend at each launch and `ViewUI`'s, no `SetField`. Extend is R-406's fill. Fit scales the view's
//! square to the window's shorter side, centred, never stretched, the rest of the window the clear colour, the fake
//! quads split at the new screen scale, finer, the shown layout's and Extend's unchanged. F3 twice, in either mode,
//! returns the layout, the view and the capture. Present mode follows the mode. Each check also runs on an input it
//! must reject (R-176, through `rejects`; gui takes no dependency on validation, R-187). The captures run on the GPU, on
//! `PRIN_GPU_BACKEND`'s backend (R-206).

use std::sync::Arc;

use eframe::egui::{self, Key, Modifiers};
use eframe::egui_wgpu;
use engine::contract::view_ui::F3Fill;

use super::f3_fallback_mock::{check_background, check_hatched, debug_then};
use super::f3_fills_window_mock::{
    canvas, check_covers, check_same_over, clear, layout, pixel, quad_lines_on, shown_px, stand_in,
};
use super::support::{click, focus, headless, mock_app, press, rejects};
use crate::app::{clear_colour, App, FigureCallback};
use crate::capture::{self, shoot, Step, FORMAT, PIXELS_PER_POINT, SIZE};
use crate::explore::top_bar::{self, DEBUG_VIEW, FILL_EXTEND, FILL_FIT, FILL_ROW, HIDE};
use crate::headless::Headless;
use crate::layout::{Layout, Placement};
use crate::mock::canvas::{FigureCanvas, MockCanvas, NO_INVALID};
use crate::mock::quads::{self, UNIT};
use crate::mock::MockEngine;
use crate::side::{EngineSide, FigureView, MockSide};

/// The steps that choose Fit from the keyboard: Tab to the top bar, Enter, → to View, Enter on to Home, ↓ to F3 hide, ↓ to the
/// row, Enter on to Extend, → to Fit, Enter.
const CHOOSE_FIT: [Step; 9] = [
    Step::Tab,
    Step::Enter,
    Step::ArrowRight,
    Step::Enter,
    Step::ArrowDown,
    Step::ArrowDown,
    Step::Enter,
    Step::ArrowRight,
    Step::Enter,
];

/// [`CHOOSE_FIT`], then F3.
fn fit_then_f3() -> Vec<Step> {
    CHOOSE_FIT.iter().chain(&[Step::F3]).copied().collect()
}

/// The keys of [`CHOOSE_FIT`] up to the row.
const TO_ROW: [Key; 6] = [
    Key::Tab,
    Key::Enter,
    Key::ArrowRight,
    Key::Enter,
    Key::ArrowDown,
    Key::ArrowDown,
];

fn frames(h: &mut Headless, app: &mut App<MockSide>, n: usize) {
    for _ in 0..n {
        let _ = h.frame(app, Vec::new());
    }
}

/// A rect `[x0, y0, x1, y1)` in pixels.
type Px = [usize; 4];

/// The whole-pixel bounding box of the pixels of `rgba` (`size` wide and high) that are not the clear colour.
fn drawn_box(rgba: &[u8], size: [usize; 2]) -> Px {
    let clear = clear();
    let mut b = [usize::MAX, usize::MAX, 0, 0];
    for y in 0..size[1] {
        for x in 0..size[0] {
            let i = (y * size[0] + x) * 4;
            if rgba[i..i + 4] != clear {
                b = [b[0].min(x), b[1].min(y), b[2].max(x + 1), b[3].max(y + 1)];
            }
        }
    }
    b
}

/// Fit's pixels in a window of `size`: everything drawn is one square, its side the window's shorter side within a
/// pixel, centred within a pixel. Returns it.
fn check_fit(rgba: &[u8], size: [usize; 2]) -> Px {
    let b = drawn_box(rgba, size);
    let (w, h) = (b[2] - b[0], b[3] - b[1]);
    let short = size[0].min(size[1]);
    assert!(w.abs_diff(short) <= 1, "width {w} of {size:?}: {b:?}");
    assert!(h.abs_diff(short) <= 1, "height {h} of {size:?}: {b:?}");
    assert!(w.abs_diff(h) <= 1, "not square: {b:?}");
    assert!(
        b[0].abs_diff(size[0] - b[2]) <= 1,
        "not centred across: {b:?}"
    );
    assert!(
        b[1].abs_diff(size[1] - b[3]) <= 1,
        "not centred down: {b:?}"
    );
    b
}

/// A mock app on a headless window of `size`, frozen, with the fill `fill` and the layer hidden by F3 or in present
/// mode, rendered at `size`.
fn hidden_capture(
    canvas: &Arc<MockCanvas>,
    size: [u32; 2],
    fill: F3Fill,
    present: bool,
) -> Vec<u8> {
    let side = MockSide::new(MockEngine::frozen(), Some(canvas.clone()));
    let mut app = App::new(side, FORMAT);
    let mut h = Headless::new(size, PIXELS_PER_POINT);
    app.view.f3_fill = fill;
    // Hidden from the first frame: the layer shown has its own least window, and this one may be under it.
    if present {
        app.present = true;
    } else {
        app.shown = false;
    }
    frames(&mut h, &mut app, 2);
    let output = h.frame(&mut app, Vec::new());
    let primitives = h.ctx.tessellate(output.shapes, PIXELS_PER_POINT);
    let colour = clear_colour(&h.ctx.global_style().visuals);
    capture::render_at(&**canvas, &h.textures, &primitives, colour, size)
}

/// The stand-in of `mock` at `placement`, drawn by the figure canvas over the capture's window, clipped to `clip`, with
/// the marks over `span`.
fn stand_in_clipped(
    canvas: &Arc<MockCanvas>,
    mock: &MockEngine,
    placement: Placement,
    clip: egui::Rect,
    span: [f64; 4],
) -> Vec<u8> {
    canvas.set_chart(mock.plane());
    canvas.set_placement(placement, mock.marks_over(span));
    let window = layout().window;
    let callback = egui_wgpu::Callback::new_paint_callback(
        window,
        FigureCallback {
            canvas: Arc::new(FigureCanvas(canvas.clone())),
            format: FORMAT,
            export: Default::default(),
        },
    );
    let primitive = egui::ClippedPrimitive {
        clip_rect: clip,
        primitive: egui::epaint::Primitive::Callback(callback),
    };
    let colour = clear_colour(&egui::Visuals::dark());
    capture::render(&**canvas, &Default::default(), &[primitive], colour)
}

/// The deepest level of `quads`, read from the narrowest quad's width, the root being `2 ROOT` wide.
fn deepest(quads: &[quads::Quad]) -> u32 {
    let narrowest = quads
        .iter()
        .map(|q| q[2] - q[0])
        .fold(f64::INFINITY, f64::min);
    (2.0 * quads::ROOT / narrowest).log2().round() as u32
}

/// The bits of the view `(z₀, q₁, q₂)`.
fn view_bits(app: &App<MockSide>) -> Vec<u64> {
    let p = &app.snapshot().sim.plane;
    [&p.z0, &p.q1, &p.q2]
        .into_iter()
        .flatten()
        .map(|v| v.to_bits())
        .collect()
}

/// The undo depth and the edits the mock has applied.
fn edits(app: &mut App<MockSide>) -> (u32, u64) {
    let depth = app.snapshot().history.undo_depth;
    (depth, app.side().engine().edits_applied())
}

#[test]
fn f3_fill_modes_row_is_in_the_view_menu_and_marked() {
    let mut tree = crate::keyboard::scopes::ScopeTree::new();
    top_bar::register(&mut tree);
    assert_eq!(
        tree.children(Some("view")),
        [
            top_bar::HOME.0,
            HIDE.0,
            FILL_ROW.0,
            DEBUG_VIEW.0,
            top_bar::SAVE_VIEW.0,
            top_bar::RESET_LAYOUT.0
        ]
    );
    assert_eq!(tree.children(Some(FILL_ROW.0)), [FILL_EXTEND.0, FILL_FIT.0]);
    let mut app = mock_app();
    let mut h = headless();
    frames(&mut h, &mut app, 2);
    click(&mut h, &mut app, "View");
    let rect = |app: &App<MockSide>, id| app.keyboard.place_of(id).map(|p| p.rect).unwrap();
    let (hide, row, debug) = (
        rect(&app, HIDE.0),
        rect(&app, FILL_ROW.0),
        rect(&app, DEBUG_VIEW.0),
    );
    assert!(row.min.y >= hide.max.y - 0.5, "{row:?} after {hide:?}");
    assert!(debug.min.y >= row.max.y - 0.5, "{debug:?} after {row:?}");
    let (extend, fit) = (rect(&app, FILL_EXTEND.0), rect(&app, FILL_FIT.0));
    assert!(row.contains_rect(extend.shrink(1.0)) && row.contains_rect(fit.shrink(1.0)));
    assert!(fit.min.x >= extend.max.x - 0.5, "one row, Extend then Fit");
    // The two options are radio buttons, the chosen one marked.
    let marked = |h: &mut Headless, app: &mut App<MockSide>, name: &str| {
        let output = h.frame(app, Vec::new());
        let update = output.platform_output.accesskit_update.expect("a tree");
        let (_, node) = update
            .nodes
            .iter()
            .find(|(_, n)| n.label() == Some(name))
            .expect(name);
        assert_eq!(node.role(), egui::accesskit::Role::RadioButton, "{name}");
        node.toggled() == Some(egui::accesskit::Toggled::True)
    };
    assert!(marked(&mut h, &mut app, FILL_EXTEND.1), "Extend at launch");
    assert!(!marked(&mut h, &mut app, FILL_FIT.1));
    app.view.f3_fill = F3Fill::Fit;
    frames(&mut h, &mut app, 1);
    assert!(!marked(&mut h, &mut app, FILL_EXTEND.1));
    assert!(marked(&mut h, &mut app, FILL_FIT.1), "Fit chosen");
    rejects("the row after Debug view", || {
        assert!(row.min.y >= debug.max.y - 0.5)
    });
}

#[test]
fn f3_fill_modes_keyboard_reaches_the_row_and_enter_chooses() {
    let mut app = mock_app();
    let mut h = headless();
    frames(&mut h, &mut app, 2);
    let (view, before) = (view_bits(&app), edits(&mut app));
    for key in TO_ROW {
        press(&mut h, &mut app, key, Modifiers::NONE);
    }
    assert_eq!(focus(&app), ["top_bar", "view", FILL_ROW.0]);
    assert_eq!(
        app.view.f3_fill,
        F3Fill::Extend,
        "the row itself chooses nothing"
    );
    press(&mut h, &mut app, Key::Enter, Modifiers::NONE);
    assert_eq!(focus(&app), ["top_bar", "view", FILL_ROW.0, FILL_EXTEND.0]);
    press(&mut h, &mut app, Key::ArrowDown, Modifiers::NONE);
    assert_eq!(
        focus(&app),
        ["top_bar", "view", FILL_ROW.0, FILL_EXTEND.0],
        "a row: ↓ stays"
    );
    press(&mut h, &mut app, Key::ArrowRight, Modifiers::NONE);
    assert_eq!(focus(&app), ["top_bar", "view", FILL_ROW.0, FILL_FIT.0]);
    assert_eq!(app.view.f3_fill, F3Fill::Extend, "moving chooses nothing");
    press(&mut h, &mut app, Key::Enter, Modifiers::NONE);
    assert_eq!(app.view.f3_fill, F3Fill::Fit, "Enter on Fit");
    press(&mut h, &mut app, Key::ArrowLeft, Modifiers::NONE);
    press(&mut h, &mut app, Key::Enter, Modifiers::NONE);
    assert_eq!(app.view.f3_fill, F3Fill::Extend, "Enter on Extend");
    // Never an edit, and the options' places exist while the menu is open on them.
    assert_eq!(edits(&mut app), before, "a SetField or an undo entry");
    assert_eq!(view_bits(&app), view);
    assert!(app.keyboard.place_of(FILL_FIT.0).is_some());
    // Control: the keys that stop on F3 hide do not reach the row.
    let mut other = mock_app();
    let mut h = headless();
    frames(&mut h, &mut other, 2);
    for key in &TO_ROW[..4] {
        press(&mut h, &mut other, *key, Modifiers::NONE);
    }
    rejects("keys that stop on F3 hide", || {
        assert_eq!(focus(&other), ["top_bar", "view", FILL_ROW.0])
    });
}

#[test]
fn f3_fill_modes_click_chooses_and_acts_at_the_next_f3() {
    let canvas = canvas();
    let side = MockSide::new(MockEngine::frozen(), Some(canvas.clone()));
    let mut app = App::new(side, FORMAT);
    let mut h = headless();
    frames(&mut h, &mut app, 2);
    let before = edits(&mut app);
    click(&mut h, &mut app, "View");
    click(&mut h, &mut app, FILL_FIT.1);
    assert_eq!(app.view.f3_fill, F3Fill::Fit);
    assert!(app.shown, "chosen with the layer shown; nothing hides yet");
    assert_eq!(
        canvas.placement(),
        layout().placement(),
        "acts at the next F3"
    );
    press(&mut h, &mut app, Key::F3, Modifiers::NONE);
    frames(&mut h, &mut app, 1);
    let square = layout().fit_rect(PIXELS_PER_POINT);
    assert_eq!(canvas.placement(), Placement::of(square, layout().window));
    assert_eq!(edits(&mut app), before, "a SetField or an undo entry");
}

/// `top_bar::activate`'s two arms, and that nothing else chooses.
#[test]
fn f3_fill_modes_activate_arms() {
    let chosen = |id| {
        let mut actions = crate::app::Actions::default();
        top_bar::activate(id, &mut actions);
        actions.f3_fill
    };
    assert_eq!(chosen(FILL_EXTEND.0), Some(F3Fill::Extend));
    assert_eq!(chosen(FILL_FIT.0), Some(F3Fill::Fit));
    assert_eq!(chosen(FILL_ROW.0), None);
    assert_eq!(chosen(HIDE.0), None);
}

#[test]
fn f3_fill_modes_extend_is_today_s_fill() {
    let canvas = canvas();
    let on = shoot(canvas.clone(), &[]);
    let off = shoot(canvas.clone(), &[Step::F3]);
    check_same_over(&on.rgba, &off.rgba, shown_px(), "the shown rect, Extend");
    check_covers(&off.rgba, "Extend covers the window");
    let placed = stand_in(&canvas, &MockEngine::frozen(), layout().placement());
    assert_eq!(
        off.rgba, placed,
        "Extend is the stand-in at the shown placement"
    );
    // Fit, then back to Extend, from the keyboard: the same capture.
    let mut back: Vec<Step> = CHOOSE_FIT.to_vec();
    back.extend([Step::ArrowLeft, Step::Enter, Step::F3]);
    assert_eq!(
        shoot(canvas.clone(), &back).rgba,
        off.rgba,
        "Fit, then Extend"
    );
    // Control: Fit is not Extend over the shown rect.
    let fit = shoot(canvas.clone(), &fit_then_f3());
    rejects("Fit taken as Extend", || {
        check_same_over(&on.rgba, &fit.rgba, shown_px(), "the shown rect, Fit")
    });
}

/// Under Extend the hook's region is the background in the presentation view and the hatch in the debug view
/// (R-468 clause 4; R-467).
#[test]
fn f3_fill_modes_extend_hook_background_and_hatch() {
    let canvas = canvas();
    let region = [-0.4, 0.2, -0.1, 0.8];
    canvas.flag_invalid(region);
    let presentation = shoot(canvas.clone(), &[Step::F3]);
    let debug = shoot(canvas.clone(), &debug_then(&[Step::F3]));
    canvas.flag_invalid(NO_INVALID);
    assert!(check_background(&presentation.rgba, region) > 0);
    assert!(check_hatched(&debug.rgba, region) > 0);
    rejects("the hatch in the presentation view", || {
        check_hatched(&presentation.rgba, region);
    });
    rejects("the background in the debug view", || {
        check_background(&debug.rgba, region);
    });
}

#[test]
fn f3_fill_modes_fit_wider_than_tall() {
    let canvas = canvas();
    let size = SIZE.map(|v| v as usize);
    let fit = shoot(canvas.clone(), &fit_then_f3());
    let b = check_fit(&fit.rgba, size);
    assert_eq!(b, [405, 0, 1755, 1350], "1350 pixels, centred in 2160");
    // Every pixel of the square is the stand-in at Fit's placement, one scale on both axes, `(s, t)` 1 : 1.
    let l = layout();
    let square = l.fit_rect(PIXELS_PER_POINT);
    let p = Placement::of(square, l.window);
    assert!(
        (f64::from(p.half[0]) * 2160.0 - f64::from(p.half[1]) * 1350.0).abs() < 1e-3,
        "one scale: {p:?}"
    );
    let mut mock = MockEngine::frozen();
    mock.set_fit(Some(l.fit_scale()));
    let placed = stand_in_clipped(&canvas, &mock, p, square, UNIT);
    assert_eq!(fit.rgba, placed, "Fit is the stand-in at its placement");
    let edges = [0, 0, 2160, 1350];
    // Controls: stretched to W × H; the stretched one covers the window and fails the square, and differs inside it.
    let stretched = stand_in(&canvas, &MockEngine::frozen(), Placement::IDENTITY);
    rejects("a Fit stretched to W × H", || {
        check_fit(&stretched, size);
    });
    rejects("a Fit stretched to W × H, pixels", || {
        check_same_over(&fit.rgba, &stretched, b, "the square, stretched")
    });
    // A square scaled to the longer side, letterboxed against the wrong one: it overflows the window's height.
    let longer = egui::Rect::from_center_size(square.center(), egui::Vec2::splat(l.window.width()));
    let wrong = stand_in_clipped(
        &canvas,
        &mock,
        Placement::of(longer, l.window),
        longer.intersect(l.window),
        UNIT,
    );
    rejects("a square scaled to the longer side", || {
        check_fit(&wrong, size);
    });
    // The shown placement left in the square.
    let shown = stand_in_clipped(&canvas, &mock, l.placement(), square, UNIT);
    rejects("the field left at the shown scale in the square", || {
        check_same_over(&fit.rgba, &shown, edges, "the shown scale")
    });
    let off_centre = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), square.size());
    let left = stand_in_clipped(
        &canvas,
        &mock,
        Placement::of(off_centre, l.window),
        off_centre,
        UNIT,
    );
    rejects("a square off centre", || {
        check_fit(&left, size);
    });
    // The rest of the window is the clear colour, not the figure: the corner pixel.
    assert_eq!(pixel(&fit.rgba, 0, 0), clear());
    assert_eq!(pixel(&fit.rgba, 2159, 1349), clear());
}

#[test]
fn f3_fill_modes_fit_taller_than_wide() {
    let canvas = canvas();
    let size = [810, 1350];
    let rgba = hidden_capture(&canvas, size, F3Fill::Fit, false);
    let b = check_fit(&rgba, size.map(|v| v as usize));
    assert_eq!(b, [0, 270, 810, 1080], "810 pixels, centred in 1350");
    let extend = hidden_capture(&canvas, size, F3Fill::Extend, false);
    rejects("Extend's window taken as Fit's", || {
        check_fit(&extend, size.map(|v| v as usize));
    });
}

/// The square's geometry at each boundary: wider, taller, exactly square, and a half pixel to round.
#[test]
fn f3_fill_modes_fit_rect_and_scale() {
    let at = |w: f32, h: f32, ppp: f32| {
        Layout::new(
            egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(w, h)),
            ppp,
        )
    };
    let square = |l: &Layout, ppp| {
        let r: egui::Rect = l.fit_rect(ppp);
        [r.min.x, r.min.y, r.max.x, r.max.y]
    };
    assert_eq!(
        square(&at(1000.0, 600.0, 1.0), 1.0),
        [200.0, 0.0, 800.0, 600.0]
    );
    assert_eq!(
        square(&at(600.0, 1000.0, 1.0), 1.0),
        [0.0, 200.0, 600.0, 800.0]
    );
    assert_eq!(
        square(&at(700.0, 700.0, 1.0), 1.0),
        [0.0, 0.0, 700.0, 700.0]
    );
    // 201 pixels of room: the corner on a whole pixel (100.5 rounds to 101), the side kept.
    assert_eq!(
        square(&at(801.0, 600.0, 1.0), 1.0),
        [101.0, 0.0, 701.0, 600.0]
    );
    // At two pixels per point, a corner on a half point is a whole pixel.
    assert_eq!(
        square(&at(801.0, 600.0, 2.0), 2.0),
        [100.5, 0.0, 700.5, 600.0]
    );
    // k: the window's shorter side over the shown figure's width, either way round.
    let wide = at(2000.0, 1000.0, 1.0);
    assert_eq!(wide.fit_scale(), 1000.0 / f64::from(wide.field.width()));
    let tall = at(1000.0, 2000.0, 1.0);
    assert_eq!(tall.fit_scale(), 1000.0 / f64::from(tall.field.width()));
    // A window too small for a figure asks for no limitless refinement: the floor at one point.
    let mut small = at(1000.0, 600.0, 1.0);
    small.field.set_width(0.0);
    assert_eq!(small.fit_scale(), 600.0);
    small.field.set_width(1.0);
    assert_eq!(small.fit_scale(), 600.0);
    small.field.set_width(2.0);
    assert_eq!(small.fit_scale(), 300.0);
    rejects("the longer side's scale", || {
        assert_eq!(wide.fit_scale(), 2000.0 / f64::from(wide.field.width()))
    });
}

/// `drawn`'s arms: shown in either mode, and hidden in Extend, are the figure as it was; hidden in Fit is the square.
#[test]
fn f3_fill_modes_drawn_arms() {
    let l = layout();
    let ppp = PIXELS_PER_POINT;
    for fill in [F3Fill::Extend, F3Fill::Fit] {
        let shown = l.drawn(true, fill, ppp);
        assert_eq!(shown.clip, l.figure);
        assert_eq!(shown.placement, l.placement());
        assert_eq!(shown.span, l.span(true));
        assert_eq!(shown.fit, None);
    }
    let extend = l.drawn(false, F3Fill::Extend, ppp);
    assert_eq!(extend.clip, l.window);
    assert_eq!(extend.placement, l.placement());
    assert_eq!(extend.span, l.span(false));
    assert_eq!(extend.fit, None);
    let fit = l.drawn(false, F3Fill::Fit, ppp);
    let square = l.fit_rect(ppp);
    assert_eq!(fit.clip, square);
    assert_eq!(fit.placement, Placement::of(square, l.window));
    assert_eq!(fit.span, UNIT);
    assert_eq!(fit.fit, Some(l.fit_scale()));
    // The figure's view in pixels: Fit's clip is the square; `of` is Extend's.
    let view = FigureView::of_drawn(&l, &fit, ppp, [1, 2, 3]);
    assert_eq!(view.clip, [405, 0, 1755, 1350]);
    assert_eq!(view.size, SIZE);
    assert_eq!(view.placement, fit.placement);
    assert_eq!(view.background, [1, 2, 3]);
    let of = FigureView::of(&l, false, ppp, [1, 2, 3]);
    assert_eq!(of.clip, [0, 0, 2160, 1350]);
    assert_eq!(of.placement, l.placement());
    rejects("Fit's view taken as Extend's", || {
        assert_eq!(view.clip, of.clip)
    });
}

/// The fake quads refine only under Fit: `k = 1` is the shown layout's tree bit for bit, `k ≥ 2` goes deeper.
#[test]
fn f3_fill_modes_quads_finer_only_in_fit() {
    let mock = MockEngine::frozen();
    let plane = mock.plane().clone();
    let shown = quads::quads(&plane);
    assert_eq!(quads::quads_at(&plane, UNIT, 1.0), shown);
    let span = layout().placement().span();
    assert_eq!(
        quads::quads_at(&plane, span, 1.0),
        quads::quads_over(&plane, span),
        "Extend's quads"
    );
    assert_eq!(
        quads::bounds_at(&plane, span, 1.0),
        quads::bounds_over(&plane, span)
    );
    for k in [2.0, 3.0, 4.0] {
        let finer = quads::quads_at(&plane, UNIT, k);
        assert!(
            deepest(&finer) > deepest(&shown),
            "k = {k}: level {} against {}",
            deepest(&finer),
            deepest(&shown)
        );
        assert!(finer.len() > shown.len(), "k = {k}");
    }
    // About log₂ k levels finer: four times the scale, two levels, the frontier's quads below the depth cap.
    assert_eq!(
        deepest(&quads::quads_at(&plane, UNIT, 4.0)),
        deepest(&shown) + 2
    );
    // The capture's k, under 2, still refines somewhere.
    let k = layout().fit_scale();
    assert!(k > 1.0 && k < 2.0, "the capture's k: {k}");
    assert!(quads::quads_at(&plane, UNIT, k).len() > shown.len());
    // Controls: quads left at the shown scale; a rule dividing by `k`, which coarsens (R-468 E3's formula as written,
    // flagged on the PR); and a rule that refines the shown layout's quads.
    rejects("quads left at the shown scale", || {
        assert!(deepest(&quads::quads_at(&plane, UNIT, 1.0)) > deepest(&shown))
    });
    rejects("a rule dividing the quad's width by k", || {
        assert!(deepest(&quads::quads_at(&plane, UNIT, 1.0 / 2.0)) > deepest(&shown))
    });
    rejects("a split rule that refines the shown layout's quads", || {
        assert_eq!(quads::quads_at(&plane, UNIT, 2.0), shown)
    });
}

/// The capture draws the bounds at Fit's scale; `mock_quad_lines` and Extend's stay at the shown scale.
#[test]
fn f3_fill_modes_quad_lines_finer_in_fit_only() {
    let canvas = canvas();
    let l = layout();
    let square = l.fit_rect(PIXELS_PER_POINT);
    let p = Placement::of(square, l.window);
    let mut steps = vec![Step::Alt1];
    steps.extend(fit_then_f3());
    let fit = shoot(canvas.clone(), &steps);
    let mut mock = MockEngine::frozen();
    quad_lines_on(&mut mock);
    mock.set_fit(Some(l.fit_scale()));
    let finer = stand_in_clipped(&canvas, &mock, p, square, UNIT);
    assert_eq!(fit.rgba, finer, "the bounds at Fit's scale");
    mock.set_fit(None);
    let coarse = stand_in_clipped(&canvas, &mock, p, square, UNIT);
    rejects("quads left at the shown scale", || {
        assert_eq!(fit.rgba, coarse)
    });
    // The shown capture and Extend's, quad lines on, are at the shown scale: the mock_quad_lines capture is as it was.
    let extend = shoot(canvas.clone(), &[Step::Alt1, Step::F3]);
    let placed = stand_in(&canvas, &mock, l.placement());
    assert_eq!(extend.rgba, placed, "Extend's bounds");
    let shown = shoot(canvas.clone(), &[Step::Alt1]);
    check_same_over(&shown.rgba, &extend.rgba, shown_px(), "the shown bounds");
}

/// The engine side: the span of the marks, and that Fit integrates what its scale asks, keeping what is held.
#[test]
fn f3_fill_modes_mock_integrates_at_fit_and_keeps() {
    let mut mock = MockEngine::frozen();
    let p = layout().placement();
    assert_eq!(mock.figure_span(p), p.span(), "outside Fit, the viewport's");
    mock.show_span(UNIT);
    let shown: Vec<_> = mock.integrated().to_vec();
    assert_eq!(shown, quads::quads(mock.plane()));
    mock.show_span(UNIT);
    assert_eq!(mock.integrated().len(), shown.len(), "the same span again");
    mock.set_fit(Some(2.0));
    assert_eq!(mock.figure_span(p), UNIT, "in Fit, the view's square");
    mock.show_span(UNIT);
    let after = mock.integrated();
    assert!(after.len() > shown.len(), "the same span at a finer scale");
    assert_eq!(&after[..shown.len()], &shown[..], "what is held is kept");
    let held = after.len();
    mock.set_fit(None);
    mock.show_span(UNIT);
    assert_eq!(
        mock.integrated().len(),
        held,
        "back: nothing new, nothing lost"
    );
    assert_eq!(mock.marks_over(UNIT), MockEngine::frozen().marks_over(UNIT));
    rejects("a span taken as the viewport's in Fit", || {
        let mut fit = MockEngine::frozen();
        fit.set_fit(Some(2.0));
        assert_eq!(fit.figure_span(p), p.span())
    });
}

/// F3 twice in `fill` on a mock app, `while_hidden` running with the layer hidden: the edits, the view, the layout rects
/// and the capture all as they were.
fn check_round_trip(
    canvas: &Arc<MockCanvas>,
    fill: F3Fill,
    while_hidden: impl FnOnce(&mut App<MockSide>),
) {
    let side = MockSide::new(MockEngine::frozen(), Some(canvas.clone()));
    let mut app = App::new(side, FORMAT);
    let mut h = headless();
    app.view.f3_fill = fill;
    frames(&mut h, &mut app, 3);
    let (view, count) = (view_bits(&app), edits(&mut app));
    let (rects, place) = (
        Layout::with_splits(h.screen(), PIXELS_PER_POINT, &app.splits),
        canvas.placement(),
    );
    let before = capture::render_frame(canvas, &mut app, &mut h);
    press(&mut h, &mut app, Key::F3, Modifiers::NONE);
    while_hidden(&mut app);
    frames(&mut h, &mut app, 2);
    let hidden = capture::render_frame(canvas, &mut app, &mut h);
    assert_ne!(hidden.rgba, before.rgba, "hidden differs from shown");
    press(&mut h, &mut app, Key::F3, Modifiers::NONE);
    frames(&mut h, &mut app, 2);
    let back = capture::render_frame(canvas, &mut app, &mut h);
    // The edits first, so a Fit that sends a `SetField` fails here and not on what it drew.
    assert_eq!(
        edits(&mut app),
        count,
        "{fill:?}: a SetField or an undo entry"
    );
    assert_eq!(view_bits(&app), view, "{fill:?}: the view");
    assert_eq!(
        back.rgba, before.rgba,
        "{fill:?}: the capture after F3 twice"
    );
    let after = Layout::with_splits(h.screen(), PIXELS_PER_POINT, &app.splits);
    assert_eq!(
        (
            after.figure,
            after.manifold_view,
            after.trajectory,
            after.footer
        ),
        (
            rects.figure,
            rects.manifold_view,
            rects.trajectory,
            rects.footer
        ),
        "{fill:?}: the layout"
    );
    assert_eq!(canvas.placement(), place, "{fill:?}: the placement");
}

#[test]
fn f3_fill_modes_f3_twice_returns_everything() {
    let canvas = canvas();
    check_round_trip(&canvas, F3Fill::Extend, |_| {});
    check_round_trip(&canvas, F3Fill::Fit, |_| {});
    // Control: a Fit that edits the zoom, one `SetField` halving the basis.
    rejects("a Fit that edits the zoom (a SetField)", || {
        check_round_trip(&canvas, F3Fill::Fit, |app| {
            let plane = app.snapshot().sim.plane.clone();
            let half = |q: &engine::contract::sim_config::Latent| q.map(|v| v * 0.5);
            app.set_field(crate::explore::manifold_view::basis_edit((
                half(&plane.q1),
                half(&plane.q2),
            )));
        })
    });
}

#[test]
fn f3_fill_modes_present_follows_the_mode() {
    let canvas = canvas();
    for fill in [F3Fill::Extend, F3Fill::Fit] {
        assert_eq!(
            hidden_capture(&canvas, SIZE, fill, true),
            hidden_capture(&canvas, SIZE, fill, false),
            "present mode against F3 in {fill:?}"
        );
    }
    let fit = hidden_capture(&canvas, SIZE, F3Fill::Fit, true);
    check_fit(&fit, SIZE.map(|v| v as usize));
    let extend = hidden_capture(&canvas, SIZE, F3Fill::Extend, true);
    rejects("present mode ignoring the mode", || assert_eq!(fit, extend));
}

/// The settings file `text` does not name the fill.
fn check_mode_not_saved(text: &str) {
    assert!(!text.contains("f3_fill") && !text.contains("Fit"), "{text}");
}

/// Extend at each launch: the choice is `ViewUI`'s, kept for the session and not across one (R-468 E4). The relaunch is
/// real: a new app reading the settings file the first saved, which a moved splitter shows it read.
#[test]
fn f3_fill_modes_extend_at_each_launch() {
    let check = |fill: F3Fill| assert_eq!(fill, F3Fill::Extend);
    assert_eq!(crate::app::initial_view().f3_fill, F3Fill::Extend);
    let dir = crate::tests::scratch_path::unique(
        None,
        format!("principia-gui-f3-fill-{}", std::process::id()),
    );
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a scratch directory");
    let launch = |path: &std::path::Path| {
        App::with_settings(
            MockSide::new(MockEngine::frozen(), None),
            FORMAT,
            crate::settings::Store::at(path),
        )
    };
    let path = dir.join("settings.json");
    let mut session = launch(&path);
    let mut h = headless();
    frames(&mut h, &mut session, 2);
    check(session.view.f3_fill);
    session.view.f3_fill = F3Fill::Fit;
    session
        .splits
        .set(crate::layout::Splitter::ManifoldFigure, 0.3);
    press(&mut h, &mut session, Key::F3, Modifiers::NONE);
    press(&mut h, &mut session, Key::F3, Modifiers::NONE);
    assert_eq!(session.view.f3_fill, F3Fill::Fit, "kept for the session");
    session.save_settings();
    let saved = std::fs::read_to_string(&path).expect("the settings saved");
    check_mode_not_saved(&saved);
    let relaunched = launch(&path);
    assert_eq!(relaunched.splits, session.splits, "the settings were read");
    check(relaunched.view.f3_fill);
    // Controls: a relaunch that came back in Fit; a settings file that holds the mode; a relaunch from a file that was
    // never saved, which shows the check on the splitter can fail.
    rejects("a mode that persists across a relaunch", || {
        check(session.view.f3_fill)
    });
    rejects("a settings file that holds the mode", || {
        check_mode_not_saved(&format!("{saved}\"f3_fill\": \"Fit\""))
    });
    rejects("a relaunch from nothing saved", || {
        assert_eq!(launch(&dir.join("unsaved.json")).splits, session.splits)
    });
    let _ = std::fs::remove_dir_all(&dir);
}

mod fill_mode_row {
    use std::sync::Arc;

    use crate::app::{clear_colour, App};
    use crate::capture::{self, render_frame, shoot, Step, FORMAT, PIXELS_PER_POINT, SIZE};
    use crate::headless::Headless;
    use crate::layout::{Layout, Splitter};
    use crate::mock::canvas::{MockCanvas, NO_INVALID};
    use crate::mock::MockEngine;
    use crate::side::{EngineSide, MockSide};
    use eframe::egui::{self, Key, Modifiers};
    use engine::contract::canvas::hatch::{hatch, hatch_stripe};
    use engine::contract::set_field::{Edit, SetField, SimField};
    use engine::contract::view_ui::F3Fill;

    /// The capture's buffer is always [`SIZE`]; a smaller window is drawn in its top-left corner.
    const STRIDE: usize = SIZE[0] as usize;

    /// A window wider than tall, not the artboard; one taller than wide; and one with an odd margin, in pixels.
    const WIDE: [u32; 2] = [1500, 900];
    const TALL: [u32; 2] = [810, 1350];
    const ODD: [u32; 2] = [1501, 900];

    /// A rect `[x0, y0, x1, y1)` in pixels.
    type Px = [usize; 4];

    /// Asserts that `check` panics: the check can fail.
    fn rejects(what: &str, check: impl FnOnce()) {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(check));
        assert!(
            outcome.is_err(),
            "the check passed on {what}, which it must reject"
        );
    }

    fn canvas() -> Arc<MockCanvas> {
        Arc::new(MockCanvas::new().expect("a GPU adapter for the mock's canvas"))
    }

    fn clear() -> [u8; 4] {
        clear_colour(&egui::Visuals::dark()).to_array()
    }

    fn px(rgba: &[u8], x: usize, y: usize) -> [u8; 4] {
        let i = (y * STRIDE + x) * 4;
        rgba[i..i + 4].try_into().unwrap()
    }

    /// Frames enough for an edit to reach the snapshot and the canvas.
    fn settle(h: &mut Headless, app: &mut App<MockSide>) {
        for _ in 0..4 {
            let _ = h.frame(app, Vec::new());
        }
    }

    fn press(h: &mut Headless, app: &mut App<MockSide>, key: Key) {
        for events in capture::key(key, Modifiers::NONE) {
            let _ = h.frame(app, events);
        }
        settle(h, app);
    }

    /// An app on the frozen mock in a window of `size`, drawing through `canvas`, settled, the fill as given.
    fn app_at(canvas: &Arc<MockCanvas>, size: [u32; 2], fill: F3Fill) -> (App<MockSide>, Headless) {
        let mut app = App::new(
            MockSide::new(MockEngine::frozen(), Some(canvas.clone())),
            FORMAT,
        );
        let mut h = Headless::new(size, PIXELS_PER_POINT);
        app.view.f3_fill = fill;
        settle(&mut h, &mut app);
        (app, h)
    }

    /// The capture in a window of `size` with the layer hidden by F3 in `fill`.
    fn hidden(canvas: &Arc<MockCanvas>, size: [u32; 2], fill: F3Fill) -> Vec<u8> {
        let mut app = App::new(
            MockSide::new(MockEngine::frozen(), Some(canvas.clone())),
            FORMAT,
        );
        let mut h = Headless::new(size, PIXELS_PER_POINT);
        app.view.f3_fill = fill;
        // Hidden from the first frame: a narrow window's shown layer is under its least size.
        app.shown = false;
        settle(&mut h, &mut app);
        render_frame(canvas, &mut app, &mut h).rgba
    }

    /// The whole-pixel bounding box, in a window of `size`, of the pixels that are not the clear colour.
    fn drawn_box(rgba: &[u8], size: [u32; 2]) -> Px {
        let clear = clear();
        let mut b = [usize::MAX, usize::MAX, 0, 0];
        for y in 0..size[1] as usize {
            for x in 0..size[0] as usize {
                if px(rgba, x, y) != clear {
                    b = [b[0].min(x), b[1].min(y), b[2].max(x + 1), b[3].max(y + 1)];
                }
            }
        }
        b
    }

    /// Geometry: everything drawn is one square, its side the window's shorter side within one pixel,
    /// centred within one pixel. Being the bounding box of what is not the clear colour, it has every other pixel clear.
    fn check_square(rgba: &[u8], size: [u32; 2]) -> Px {
        let b = drawn_box(rgba, size);
        let (w, h) = (b[2] - b[0], b[3] - b[1]);
        let short = size[0].min(size[1]) as usize;
        assert!(w.abs_diff(short) <= 1, "width {w} in {size:?}: {b:?}");
        assert!(h.abs_diff(short) <= 1, "height {h} in {size:?}: {b:?}");
        assert!(
            b[0].abs_diff(size[0] as usize - b[2]) <= 1,
            "not centred across in {size:?}: {b:?}"
        );
        assert!(
            b[1].abs_diff(size[1] as usize - b[3]) <= 1,
            "not centred down in {size:?}: {b:?}"
        );
        b
    }

    /// The window pixel of `(s, t)` in a rect `[x0, y0, x1, y1]`, `t` Y-up.
    fn at(rect: [f64; 4], s: f64, t: f64) -> (usize, usize) {
        let (s, t) = (s.clamp(0.0, 0.999), t.clamp(0.001, 1.0));
        (
            (rect[0] + s * (rect[2] - rect[0])).floor() as usize,
            (rect[3] - t * (rect[3] - rect[1])).floor() as usize,
        )
    }

    /// The mean difference, on a grid inside the square `q` of `fit`, between the pixel at `(s, t)` read through `read` and
    /// the Extend capture's pixel at `(s, t)` in the field's rect `field`.
    fn disagreement(
        fit: &[u8],
        extend: &[u8],
        q: Px,
        field: [f64; 4],
        read: impl Fn(f64, f64) -> (f64, f64),
    ) -> f64 {
        const N: usize = 48;
        let square = q.map(|v| v as f64);
        let mut sum = 0.0;
        for i in 0..N {
            for j in 0..N {
                let (s, t) = ((i as f64 + 0.5) / N as f64, (j as f64 + 0.5) / N as f64);
                let (a, b) = read(s, t);
                let (fx, fy) = at(square, a, b);
                let (ex, ey) = at(field, s, t);
                let (p, e) = (px(fit, fx, fy), px(extend, ex, ey));
                sum += (0..3).map(|c| f64::from(p[c].abs_diff(e[c]))).sum::<f64>();
            }
        }
        sum / (N * N) as f64
    }

    /// The square `q` of `fit` holds the view's `[0, 1]²` at one scale: its `(s, t)` agrees with the Extend capture's better
    /// than any wrong reading of it, or the unscaled field, does. `aspect` is the window's longer side over its shorter, for the stretched reading:
    /// a figure stretched to `W × H` has, in the centred square, `(s, t)` further from the middle by `aspect` along that side.
    fn check_holds_the_view(fit: &[u8], extend: &[u8], q: Px, field: [f64; 4], size: [u32; 2]) {
        let aspect = f64::from(size[0].max(size[1])) / f64::from(size[0].min(size[1]));
        let across = size[0] > size[1];
        let right = disagreement(fit, extend, q, field, |s, t| (s, t));
        let wrong: [(&str, f64); 5] = [
            (
                "mirrored in s",
                disagreement(fit, extend, q, field, |s, t| (1.0 - s, t)),
            ),
            (
                "mirrored in t",
                disagreement(fit, extend, q, field, |s, t| (s, 1.0 - t)),
            ),
            (
                "the field's middle half only",
                disagreement(fit, extend, q, field, |s, t| (2.0 * s - 0.5, 2.0 * t - 0.5)),
            ),
            (
                "a larger span than the view's",
                disagreement(fit, extend, q, field, |s, t| {
                    (0.25 + s / 2.0, 0.25 + t / 2.0)
                }),
            ),
            (
                "stretched to the window",
                disagreement(fit, extend, q, field, |s, t| {
                    if across {
                        (0.5 + (s - 0.5) * aspect, t)
                    } else {
                        (s, 0.5 + (t - 0.5) * aspect)
                    }
                }),
            ),
        ];
        // And better than the window's own pixels at the shown scale, Extend's capture read in the same square: a smooth
        // field agrees with itself nearby, so the readings above alone would pass that picture.
        let unscaled = disagreement(extend, extend, q, field, |s, t| (s, t));
        assert!(
            right < unscaled,
            "the shown scale: {unscaled} against the view's {right}"
        );
        for (name, d) in wrong {
            assert!(right < d, "{name}: {d} against the view's {right}");
        }
    }

    /// The field's rect in pixels in a window of `size`, the shown layout's.
    fn field_px(size: [u32; 2]) -> [f64; 4] {
        let screen = Headless::new(size, PIXELS_PER_POINT).screen();
        let r = Layout::new(screen, PIXELS_PER_POINT).field;
        [r.min.x, r.min.y, r.max.x, r.max.y].map(|v| f64::from(v * PIXELS_PER_POINT))
    }

    /// The keys from launch to the row: Tab to the top bar, Enter, → to View, Enter (on Home), ↓ to F3 hide, ↓ to the row.
    const TO_ROW: [Key; 6] = [
        Key::Tab,
        Key::Enter,
        Key::ArrowRight,
        Key::Enter,
        Key::ArrowDown,
        Key::ArrowDown,
    ];

    /// [`TO_ROW`] as a capture's steps, then Enter on to Extend, → to Fit, Enter.
    const CHOOSE_FIT: [Step; 9] = [
        Step::Tab,
        Step::Enter,
        Step::ArrowRight,
        Step::Enter,
        Step::ArrowDown,
        Step::ArrowDown,
        Step::Enter,
        Step::ArrowRight,
        Step::Enter,
    ];

    fn fit_then(more: &[Step]) -> Vec<Step> {
        CHOOSE_FIT.iter().chain(more).copied().collect()
    }

    // ── The row ─────────────────────────────────────────────────────────────────────────────────────────────────────────

    /// The accessible nodes of a frame: name, rect in points, role and whether toggled.
    fn nodes(
        h: &mut Headless,
        app: &mut App<MockSide>,
    ) -> Vec<(
        String,
        egui::accesskit::Role,
        Option<egui::accesskit::Toggled>,
    )> {
        let output = h.frame(app, Vec::new());
        let update = output.platform_output.accesskit_update.expect("a tree");
        update
            .nodes
            .iter()
            .filter_map(|(_, n)| n.label().map(|l| (l.to_string(), n.role(), n.toggled())))
            .collect()
    }

    /// A node's rect in pixels, by its accessible name.
    fn rect_of(h: &mut Headless, app: &mut App<MockSide>, name: &str) -> [f64; 4] {
        let out = h.frame(app, Vec::new());
        h.names(&out)
            .into_iter()
            .find(|n| n.name == name)
            .and_then(|n| n.rect)
            .unwrap_or_else(|| panic!("no node named `{name}` with a rect"))
    }

    fn click(h: &mut Headless, app: &mut App<MockSide>, name: &str) {
        let r = rect_of(h, app, name);
        let ppp = f64::from(PIXELS_PER_POINT);
        let centre = egui::pos2(
            ((r[0] + r[2]) / 2.0 / ppp) as f32,
            ((r[1] + r[3]) / 2.0 / ppp) as f32,
        );
        for events in capture::click(centre) {
            let _ = h.frame(app, events);
        }
        settle(h, app);
    }

    /// View's rows in order, as drawn, the options on one row.
    fn check_order(hide: [f64; 4], extend: [f64; 4], fit: [f64; 4], debug: [f64; 4]) {
        assert!(extend[1] >= hide[3] - 1.0, "the row after F3 hide");
        assert!(debug[1] >= extend[3] - 1.0, "the row before Debug view");
        let middle = |r: [f64; 4]| (r[1] + r[3]) / 2.0;
        assert!(
            (middle(extend) - middle(fit)).abs() < (extend[3] - extend[1]),
            "one row"
        );
        assert!(fit[0] >= extend[2] - 1.0, "Extend, then Fit");
    }

    #[test]
    fn row_is_after_f3_hide_two_radios_extend_marked() {
        let canvas = canvas();
        let (mut app, mut h) = app_at(&canvas, SIZE, F3Fill::default());
        assert_eq!(app.view.f3_fill, F3Fill::Extend, "Extend at launch");
        click(&mut h, &mut app, "View");
        let (hide, extend, fit, debug) = (
            rect_of(&mut h, &mut app, "F3 hide"),
            rect_of(&mut h, &mut app, "Extend"),
            rect_of(&mut h, &mut app, "Fit"),
            rect_of(&mut h, &mut app, "Debug view"),
        );
        check_order(hide, extend, fit, debug);
        rejects("the row and Debug view swapped", || {
            check_order(hide, debug, fit, extend)
        });
        let marked = |list: &[(
            String,
            egui::accesskit::Role,
            Option<egui::accesskit::Toggled>,
        )],
                      name: &str| {
            let n = list.iter().find(|n| n.0 == name).expect(name);
            assert_eq!(n.1, egui::accesskit::Role::RadioButton, "{name} is a radio");
            n.2 == Some(egui::accesskit::Toggled::True)
        };
        let list = nodes(&mut h, &mut app);
        assert!(marked(&list, "Extend") && !marked(&list, "Fit"));
        // Clicked, the mark moves, the layer stays shown and the view does not change: it acts at the next F3.
        let placed = canvas.placement();
        let depth = app.snapshot().history.undo_depth;
        click(&mut h, &mut app, "Fit");
        assert_eq!(app.view.f3_fill, F3Fill::Fit);
        assert!(app.shown);
        assert_eq!(canvas.placement(), placed, "the row acts at the next F3");
        assert_eq!(app.snapshot().history.undo_depth, depth, "an undo entry");
        press(&mut h, &mut app, Key::F3);
        assert_ne!(canvas.placement(), placed, "F3 acts on it");
    }

    #[test]
    fn row_keyboard_enter_chooses_moving_does_not() {
        let canvas = canvas();
        let (mut app, mut h) = app_at(&canvas, SIZE, F3Fill::default());
        let (sim, depth, lines) = (
            app.snapshot().sim.clone(),
            app.snapshot().history.undo_depth,
            app.console().len(),
        );
        for key in TO_ROW {
            press(&mut h, &mut app, key);
        }
        press(&mut h, &mut app, Key::Enter);
        assert_eq!(app.view.f3_fill, F3Fill::Extend, "Enter on the row itself");
        press(&mut h, &mut app, Key::ArrowRight);
        assert_eq!(app.view.f3_fill, F3Fill::Extend, "moving to Fit");
        press(&mut h, &mut app, Key::Enter);
        assert_eq!(app.view.f3_fill, F3Fill::Fit, "Enter on Fit");
        press(&mut h, &mut app, Key::ArrowLeft);
        assert_eq!(app.view.f3_fill, F3Fill::Fit, "moving back to Extend");
        press(&mut h, &mut app, Key::Enter);
        assert_eq!(app.view.f3_fill, F3Fill::Extend, "Enter on Extend");
        assert_eq!(app.snapshot().sim, sim, "the view changed");
        assert_eq!(app.snapshot().history.undo_depth, depth, "an undo entry");
        let set_fields = app.console()[lines..]
            .iter()
            .filter(|e| e.message.starts_with("SetField"))
            .count();
        assert_eq!(set_fields, 0, "a SetField");
        // Control: without the ↓, Enter and → act on F3 hide and on View's neighbours, and Fit is not chosen.
        let (mut other, mut h) = app_at(&canvas, SIZE, F3Fill::default());
        for key in &TO_ROW[..5] {
            press(&mut h, &mut other, *key);
        }
        for key in [Key::ArrowRight, Key::Enter] {
            press(&mut h, &mut other, key);
        }
        rejects("keys that never reach the row", || {
            assert_eq!(other.view.f3_fill, F3Fill::Fit)
        });
    }

    // ── Fit's pixels ────────────────────────────────────────────────────────────────────────────────────────────────────

    /// The acceptance's own capture, the one `mock_f3_fit` records: from launch, by the keyboard, then F3.
    #[test]
    fn fit_capture_case_from_the_keyboard() {
        let canvas = canvas();
        let fit = shoot(canvas.clone(), &fit_then(&[Step::F3]));
        let b = check_square(&fit.rgba, SIZE);
        assert_eq!(b, [405, 0, 1755, 1350], "1350 of 2160, centred");
        let extend = shoot(canvas.clone(), &[Step::F3]);
        check_holds_the_view(&fit.rgba, &extend.rgba, b, field_px(SIZE), SIZE);
        // Controls: Extend's capture is no Fit, on either check, and F3 without the choice is Extend.
        rejects("Extend's capture as a square", || {
            check_square(&extend.rgba, SIZE);
        });
        rejects("Extend's capture as holding the view", || {
            check_holds_the_view(&extend.rgba, &extend.rgba, b, field_px(SIZE), SIZE)
        });
    }

    #[test]
    fn fit_wider_taller_and_an_odd_margin() {
        let canvas = canvas();
        let cases: [([u32; 2], Px); 3] = [
            (WIDE, [300, 0, 1200, 900]),
            (TALL, [0, 270, 810, 1080]),
            // 601 pixels of margin: 300 and 301, either way round.
            (ODD, [0, 0, 0, 0]),
        ];
        for (size, expected) in cases {
            let fit = hidden(&canvas, size, F3Fill::Fit);
            let b = check_square(&fit, size);
            if expected != [0; 4] {
                assert_eq!(b, expected, "{size:?}");
            }
            let extend = hidden(&canvas, size, F3Fill::Extend);
            check_holds_the_view(&fit, &extend, b, field_px(size), size);
            rejects("Extend's window taken as Fit's", || {
                check_square(&extend, size);
            });
            rejects("a square that spans the longer side", || {
                let long = size[0].max(size[1]) as usize;
                let (w, h) = (b[2] - b[0], b[3] - b[1]);
                assert!(w.abs_diff(long) <= 1 && h.abs_diff(long) <= 1);
            });
        }
    }

    /// Everything outside the square, past `[0, 1]²` included, is the canvas background, whatever the hook flags
    /// there and in the debug view too.
    #[test]
    fn fit_shows_nothing_past_the_square_in_the_debug_view() {
        let canvas = canvas();
        let (mut app, mut h) = app_at(&canvas, SIZE, F3Fill::Fit);
        canvas.flag_invalid([-0.5, -0.5, 0.0, 1.5]);
        app.set_field(SetField {
            edit: Edit::Render(engine::contract::set_field::RenderField::DebugView(true)),
            no_history: false,
        });
        settle(&mut h, &mut app);
        press(&mut h, &mut app, Key::F3);
        let debug = render_frame(&canvas, &mut app, &mut h).rgba;
        canvas.flag_invalid(NO_INVALID);
        let b = check_square(&debug, SIZE);
        assert_eq!(b, [405, 0, 1755, 1350], "a hatch past the square");
        // Control: Extend, the same hook and view: the hatch is there, so the square is not.
        let (mut other, mut h) = app_at(&canvas, SIZE, F3Fill::Extend);
        canvas.flag_invalid([-0.5, -0.5, 0.0, 1.5]);
        other.set_field(SetField {
            edit: Edit::Render(engine::contract::set_field::RenderField::DebugView(true)),
            no_history: false,
        });
        settle(&mut h, &mut other);
        press(&mut h, &mut other, Key::F3);
        let extend = render_frame(&canvas, &mut other, &mut h).rgba;
        canvas.flag_invalid(NO_INVALID);
        rejects("Extend's debug capture", || {
            check_square(&extend, SIZE);
        });
    }

    /// A hook's region inside `[0, 1]²` lands in the square where `(s, t)` says: the background in the presentation view
    /// and the hatch in the debug view.
    #[test]
    fn fit_region_inside_the_square_lands_at_its_s_t() {
        let canvas = canvas();
        let region = [0.25_f32, 0.5, 0.5, 0.75];
        let square = [405.0, 0.0, 1755.0, 1350.0];
        let shot = |debug: bool| {
            let (mut app, mut h) = app_at(&canvas, SIZE, F3Fill::Fit);
            canvas.flag_invalid(region);
            if debug {
                app.set_field(SetField {
                    edit: Edit::Render(engine::contract::set_field::RenderField::DebugView(true)),
                    no_history: false,
                });
                settle(&mut h, &mut app);
            }
            press(&mut h, &mut app, Key::F3);
            let rgba = render_frame(&canvas, &mut app, &mut h).rgba;
            canvas.flag_invalid(NO_INVALID);
            rgba
        };
        let (presentation, debug) = (shot(false), shot(true));
        let clear = clear();
        let is_hatch = |rgba: &[u8], x: usize, y: usize| {
            let [r, g, b] = hatch().colours[hatch_stripe([x as f64 + 0.5, y as f64 + 0.5])];
            px(rgba, x, y) == [r, g, b, 255]
        };
        let inside = at(square, 0.375, 0.625);
        assert_eq!(px(&presentation, inside.0, inside.1), clear, "the region");
        assert!(is_hatch(&debug, inside.0, inside.1), "the region, debug");
        // Below it in t and right of it in s, the field: so the region is at `(s, t)`, `t` Y-up, not mirrored.
        for (s, t) in [(0.375, 0.375), (0.625, 0.625)] {
            let (x, y) = at(square, s, t);
            assert_ne!(px(&presentation, x, y), clear, "({s}, {t})");
            assert!(!is_hatch(&debug, x, y), "({s}, {t}), debug");
        }
        rejects("the region's pixel read as outside it", || {
            assert_ne!(px(&presentation, inside.0, inside.1), clear)
        });
    }

    // ── The quads ───────────────────────────────────────────────────────────────────────────────────────────────────────

    /// The deepest level the quads reach, as the narrowest quad's width: the smaller the deeper.
    fn narrowest(quads: &[crate::mock::quads::Quad]) -> f64 {
        quads
            .iter()
            .map(|q| q[2] - q[0])
            .fold(f64::INFINITY, f64::min)
    }

    /// A window taller than wide, large enough for the shown layer's panels (no pixels are read from it).
    const TALL_SHOWN: [u32; 2] = [1620, 2700];

    /// `k ≥ 2`: a window taller than wide gives it, its shorter side over the shown figure's width.
    fn tall_k() -> f64 {
        let f = field_px(TALL_SHOWN);
        f64::from(TALL_SHOWN[0]) / (f[2] - f[0])
    }

    #[test]
    fn quads_finer_in_fit_at_k_2_kept_and_extend_unchanged() {
        assert!(tall_k() >= 2.0, "the window's k: {}", tall_k());
        let canvas = canvas();
        let (mut fit, mut h) = app_at(&canvas, TALL_SHOWN, F3Fill::Fit);
        let shown: Vec<_> = fit.side().engine().integrated().to_vec();
        assert!(!shown.is_empty());
        press(&mut h, &mut fit, Key::F3);
        let in_fit: Vec<_> = fit.side().engine().integrated().to_vec();
        // Finer: the deepest level is greater, about log₂ k, so at least one level at `k ≥ 2`.
        assert!(
            narrowest(&in_fit) <= narrowest(&shown) / 2.0,
            "Fit's narrowest {} against the shown {}",
            narrowest(&in_fit),
            narrowest(&shown)
        );
        // Those already computed are kept.
        for q in &shown {
            assert!(in_fit.contains(q), "a computed quad dropped: {q:?}");
        }
        // Extend, in the same window: more quads at the shown size, none finer.
        let (mut extend, mut h) = app_at(&canvas, TALL_SHOWN, F3Fill::Extend);
        press(&mut h, &mut extend, Key::F3);
        let in_extend: Vec<_> = extend.side().engine().integrated().to_vec();
        assert_eq!(
            narrowest(&in_extend),
            narrowest(&shown),
            "Extend refined the quads"
        );
        for q in &shown {
            assert!(in_extend.contains(q), "Extend dropped {q:?}");
        }
        assert!(narrowest(&in_fit) < narrowest(&in_extend));
        // Controls: quads left at the shown scale, and a rule that coarsens, are not finer.
        rejects("quads left at the shown scale", || {
            assert!(narrowest(&shown) <= narrowest(&shown) / 2.0)
        });
        let plane = extend.side().engine().plane().clone();
        let coarser = crate::mock::quads::quads_at(&plane, [0.0, 0.0, 1.0, 1.0], 1.0 / tall_k());
        rejects("a split rule dividing by k", || {
            assert!(narrowest(&coarser) <= narrowest(&shown) / 2.0)
        });
    }

    /// The quad-lines capture, shown and in Extend, is the same before and after a trip through Fit, whose finer bounds
    /// must not stay; and Fit's bounds are finer than the shown layout's, seen on the pixels.
    #[test]
    fn quads_quad_lines_unchanged_after_fit() {
        let canvas = canvas();
        let shown = shoot(canvas.clone(), &[Step::Alt1]);
        let back = {
            let (mut app, mut h) = app_at(&canvas, SIZE, F3Fill::default());
            for events in capture::key(Key::Num1, Modifiers::ALT) {
                let _ = h.frame(&mut app, events);
            }
            settle(&mut h, &mut app);
            let before = render_frame(&canvas, &mut app, &mut h).rgba;
            assert!(before == shown.rgba, "the quad lines, shown");
            app.view.f3_fill = F3Fill::Fit;
            press(&mut h, &mut app, Key::F3);
            let fit = render_frame(&canvas, &mut app, &mut h).rgba;
            assert!(fit != before, "Fit drew the shown capture");
            press(&mut h, &mut app, Key::F3);
            render_frame(&canvas, &mut app, &mut h).rgba
        };
        assert!(
            back == shown.rgba,
            "Fit's bounds stayed in the shown layout"
        );
        // Control: the same comparison on Extend's capture, which holds more bounds around the rect.
        let off = shoot(canvas.clone(), &[Step::Alt1, Step::F3]);
        rejects("the shown capture against Extend's", || {
            assert!(back == off.rgba)
        });
    }

    // ── F3 twice ────────────────────────────────────────────────────────────────────────────────────────────────────────

    /// What F3 twice must return: the layout's rects, the view's bits, the undo depth, the applied edits and the capture.
    #[derive(Clone, PartialEq, Debug)]
    struct Everything {
        rects: [egui::Rect; 4],
        view: Vec<u64>,
        depth: u32,
        edits: u64,
        rgba: Vec<u8>,
    }

    fn everything(canvas: &MockCanvas, app: &mut App<MockSide>, h: &mut Headless) -> Everything {
        let l = Layout::with_splits(h.screen(), PIXELS_PER_POINT, &app.splits);
        let p = &app.snapshot().sim.plane;
        let view = [&p.z0, &p.q1, &p.q2]
            .into_iter()
            .flatten()
            .map(|v| v.to_bits())
            .collect();
        let depth = app.snapshot().history.undo_depth;
        let edits = app.side().engine().edits_applied();
        let rgba = render_frame(canvas, app, h).rgba;
        Everything {
            rects: [l.figure, l.manifold_view, l.trajectory, l.footer],
            view,
            depth,
            edits,
            rgba,
        }
    }

    /// F3 twice from a view moved off the launch view and a splitter moved off its default, in either mode.
    #[test]
    fn f3_twice_returns_everything_from_a_moved_view() {
        let canvas = canvas();
        for fill in [F3Fill::Extend, F3Fill::Fit] {
            let (mut app, mut h) = app_at(&canvas, SIZE, fill);
            let mut z0 = app.snapshot().sim.plane.z0;
            z0[0] += 0.125;
            app.set_field(SetField {
                edit: Edit::Sim(SimField::Z0(z0)),
                no_history: false,
            });
            let at = app.splits.get(Splitter::ManifoldFigure) + 0.03;
            app.splits.set(Splitter::ManifoldFigure, at);
            settle(&mut h, &mut app);
            let before = everything(&canvas, &mut app, &mut h);
            press(&mut h, &mut app, Key::F3);
            let hidden = everything(&canvas, &mut app, &mut h);
            assert!(hidden.rgba != before.rgba, "{fill:?}: F3 hid nothing");
            assert_eq!(hidden.view, before.view, "{fill:?}: F3 moved the view");
            assert_eq!(hidden.depth, before.depth, "{fill:?}: an undo entry");
            assert_eq!(hidden.edits, before.edits, "{fill:?}: a SetField");
            if fill == F3Fill::Fit {
                check_square(&hidden.rgba, SIZE);
            }
            press(&mut h, &mut app, Key::F3);
            let back = everything(&canvas, &mut app, &mut h);
            assert!(back == before, "{fill:?}: F3 twice changed something");
            assert_eq!(app.view.f3_fill, fill, "the mode kept through F3");
            // Control: a Fit that edits the zoom, a SetField, fails on the same comparison.
            let mut z0 = app.snapshot().sim.plane.z0;
            z0[1] += 0.0625;
            app.set_field(SetField {
                edit: Edit::Sim(SimField::Z0(z0)),
                no_history: false,
            });
            settle(&mut h, &mut app);
            let edited = everything(&canvas, &mut app, &mut h);
            rejects("an edit between the two presses", || {
                assert!(edited == before)
            });
        }
    }

    /// Fit's square does not follow the splitters: the view's square, scaled to the window's shorter side, whatever the
    /// shown figure's rect was dragged to.
    #[test]
    fn fit_same_with_a_splitter_moved() {
        let canvas = canvas();
        let plain = hidden(&canvas, SIZE, F3Fill::Fit);
        let (mut app, mut h) = app_at(&canvas, SIZE, F3Fill::Fit);
        let at = app.splits.get(Splitter::ManifoldFigure) + 0.05;
        app.splits.set(Splitter::ManifoldFigure, at);
        settle(&mut h, &mut app);
        press(&mut h, &mut app, Key::F3);
        let moved = render_frame(&canvas, &mut app, &mut h).rgba;
        assert!(moved == plain, "Fit read the splitters");
        let extend = hidden(&canvas, SIZE, F3Fill::Extend);
        rejects("Extend against Fit", || assert!(extend == plain));
    }

    // ── Present mode and the session ────────────────────────────────────────────────────────────────────────────────────

    #[test]
    fn present_follows_the_mode() {
        let canvas = canvas();
        let presented = |fill| {
            let (mut app, mut h) = app_at(&canvas, SIZE, fill);
            app.present = true;
            settle(&mut h, &mut app);
            render_frame(&canvas, &mut app, &mut h).rgba
        };
        let (present_fit, present_extend) = (presented(F3Fill::Fit), presented(F3Fill::Extend));
        let (f3_fit, f3_extend) = (
            hidden(&canvas, SIZE, F3Fill::Fit),
            hidden(&canvas, SIZE, F3Fill::Extend),
        );
        assert!(
            present_fit == f3_fit,
            "present mode in Fit against F3 in Fit"
        );
        assert!(present_extend == f3_extend, "and in Extend");
        check_square(&present_fit, SIZE);
        rejects("present mode ignoring the mode", || {
            assert!(present_fit == f3_extend)
        });
    }

    /// Extend at each launch: a new app is Extend after a session that chose Fit, and the settings the first would save
    /// hold no fill (E4: "not kept across sessions"); within the session the choice stays.
    #[test]
    fn extend_at_each_launch_kept_for_the_session() {
        let canvas = canvas();
        let (mut first, mut h) = app_at(&canvas, SIZE, F3Fill::default());
        first.view.f3_fill = F3Fill::Fit;
        press(&mut h, &mut first, Key::F3);
        press(&mut h, &mut first, Key::F3);
        assert_eq!(first.view.f3_fill, F3Fill::Fit, "kept for the session");
        let saved = crate::settings::Settings::default()
            .to_json()
            .to_lowercase();
        assert!(!saved.contains("fill") && !saved.contains("fit"), "{saved}");
        let relaunched = App::new(
            MockSide::new(MockEngine::frozen(), Some(canvas.clone())),
            FORMAT,
        );
        assert_eq!(relaunched.view.f3_fill, F3Fill::Extend, "Extend at launch");
        rejects("a mode that persists across a relaunch", || {
            assert_eq!(first.view.f3_fill, F3Fill::Extend)
        });
    }
}

/// `f3_fill_labels`: with the egui layer hidden the real engine's figure fills the window at the shown figure's scale
/// (the labels are `chart_class_every_window_pixel_is_labelled`).
mod fill_labels {
    use engine::contract::view_ui::F3Fill;
    use engine::quadtree::grid::Grid;
    use engine::quadtree::ViewMap;

    use super::super::f3_fills_window_mock::layout;
    use super::super::support::rejects;
    use crate::capture::PIXELS_PER_POINT;
    use crate::real::quadtree::{span_rect, MAX_QUADS, START_LEVEL};

    /// With F3 off the figure is more of the plane at the shown scale. Criterion: the placement of the field is the
    /// same with the layer hidden as shown (the same scale, nothing stretched); the hidden span holds the shown one
    /// and reaches past it on at least one side; and the grid of quads covering the hidden span, at the same level,
    /// holds every cell of the shown grid and more.
    fn check_fill(fill: F3Fill) {
        let l = layout();
        let (on, off) = (
            l.drawn(true, F3Fill::Extend, PIXELS_PER_POINT),
            l.drawn(false, fill, PIXELS_PER_POINT),
        );
        assert_eq!(
            on.placement, off.placement,
            "the figure is not at the shown scale"
        );
        let holds = off.span[0] <= on.span[0]
            && off.span[1] <= on.span[1]
            && off.span[2] >= on.span[2]
            && off.span[3] >= on.span[3];
        assert!(
            holds && off.span != on.span,
            "the hidden figure does not reach past the shown one: {:?} against {:?}",
            off.span,
            on.span
        );
        let map = ViewMap::identity();
        let cover = |span| Grid::covering(span_rect(&map, span), START_LEVEL, MAX_QUADS);
        let (shown, window) = (cover(on.span), cover(off.span));
        assert!(
            window.len() > shown.len(),
            "no more cells than the shown grid's"
        );
        for cell in shown.cells() {
            assert!(
                window.position(cell).is_some(),
                "the shown cell {cell:?} is not in the fill"
            );
        }
    }

    #[test]
    fn f3_fill_labels_scale() {
        check_fill(F3Fill::Extend);
        rejects("the shown view stretched to the window", || {
            check_fill(F3Fill::Fit)
        });
    }
}
