//! `mock_layout_splitters` (REQ-GUI-213; R-462 J1, J2, J3, J6; render_gui_spec §G2's Layout): on the mock, pointer
//! scripts on the five splitters. A drag on each moves that boundary by the drag, the canvas taking the rest; a drag
//! past a minimum stops there, for every panel and the canvas; a double-click returns that splitter, and only it, to
//! its default; a splitter shows a resize cursor on hover and is no keyboard element; the ring follows a resized
//! scope's rect. Each check also runs on an outcome it must reject (R-176, through `rejects`; gui takes no dependency
//! on validation, R-187): a fixed layout, today's before R-462, and a splitter that closes the canvas.

use eframe::egui::{self, pos2, vec2, CursorIcon, Event, PointerButton, Pos2, Rect};

use super::support::{headless, keys_on, mock_app, rejects};
use crate::app::App;
use crate::explore::breadcrumb::RING_WIDTH;
use crate::headless::Headless;
use crate::layout::{
    Layout, Splits, Splitter, MIN_BOTTOM_H, MIN_CANVAS_W, MIN_COMPASS_W, MIN_LEGEND_W,
    MIN_MANIFOLD_W, MIN_TIME_W, MIN_TOP_H, MIN_TRAJECTORY_W,
};
use crate::side::MockSide;

const NONE: egui::Modifiers = egui::Modifiers::NONE;

/// The app's layout as it stands on `h`.
pub(super) fn current(h: &Headless, app: &App<MockSide>) -> Layout {
    Layout::with_splits(h.screen(), h.pixels_per_point(), &app.splits)
}

/// A point on `splitter`'s handle in `layout`: on its boundary, halfway along the handle.
pub(super) fn on_handle(layout: &Layout, splitter: Splitter) -> Pos2 {
    let c = layout.handle(splitter).center();
    if splitter.across() {
        pos2(layout.edge(splitter), c.y)
    } else {
        pos2(c.x, layout.edge(splitter))
    }
}

/// A primary drag from `from` to `to`, in two moves, then frames to settle.
pub(super) fn drag(h: &mut Headless, app: &mut App<MockSide>, from: Pos2, to: Pos2) {
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: NONE,
    };
    for events in [
        vec![Event::PointerMoved(from)],
        vec![button(from, true)],
        vec![Event::PointerMoved(from + (to - from) / 2.0)],
        vec![Event::PointerMoved(to)],
        vec![button(to, false)],
        Vec::new(),
        Vec::new(),
    ] {
        let _ = h.frame(app, events);
    }
}

/// A drag on `splitter` by `by` points along it.
pub(super) fn drag_splitter(
    h: &mut Headless,
    app: &mut App<MockSide>,
    splitter: Splitter,
    by: f32,
) {
    let from = on_handle(&current(h, app), splitter);
    let d = if splitter.across() {
        vec2(by, 0.0)
    } else {
        vec2(0.0, by)
    };
    drag(h, app, from, from + d);
}

/// A double-click at `at`: two clicks 0.05 s apart.
fn double_click(h: &mut Headless, app: &mut App<MockSide>, at: Pos2) {
    h.set_frame_step(0.05);
    for _ in 0..2 {
        for events in crate::capture::click(at) {
            let _ = h.frame(app, events);
        }
    }
    h.set_frame_step(crate::headless::FRAME_S);
    let _ = h.frame(app, Vec::new());
}

/// An app on the mock, settled.
fn settled() -> (App<MockSide>, Headless) {
    let mut app = mock_app();
    let mut h = headless();
    for _ in 0..3 {
        let _ = h.frame(&mut app, Vec::new());
    }
    (app, h)
}

/// Checks that `after` is `before` with `splitter` moved by `by` and nothing else: its boundary `by` points on, the
/// panels on its far sides unmoved, the canvas taking the rest: wider or taller by what the panels gave up.
fn check_moved(before: &Layout, after: &Layout, splitter: Splitter, by: f32) {
    let near = |a: f32, b: f32, what: &str| {
        assert!((a - b).abs() < 1e-3, "{splitter:?}: {what} {a}, want {b}")
    };
    near(
        after.edge(splitter),
        before.edge(splitter) + by,
        "the boundary",
    );
    for other in Splitter::ALL.into_iter().filter(|s| *s != splitter) {
        near(after.edge(other), before.edge(other), "another boundary");
    }
    let (w, h) = (
        after.figure.width() - before.figure.width(),
        after.figure.height() - before.figure.height(),
    );
    match splitter {
        Splitter::ManifoldFigure => {
            near(w, -by, "the canvas's width");
            assert_eq!(after.trajectory, before.trajectory);
        }
        Splitter::FigureTrajectory => {
            near(w, by, "the canvas's width");
            assert_eq!(after.manifold_view, before.manifold_view);
        }
        Splitter::TopBottom => {
            near(h, by, "the canvas's height");
            near(
                after.bottom_row.height(),
                before.bottom_row.height() - by,
                "the bottom row",
            );
        }
        Splitter::CompassTime | Splitter::TimeLegend => {
            assert_eq!(after.figure, before.figure, "the canvas");
        }
    }
}

#[test]
fn mock_layout_splitters_a_drag_moves_each_boundary_by_the_drag() {
    for splitter in Splitter::ALL {
        // Each way, within the minimums: the compass opens 354 wide on the capture's window, 8 over its least.
        let less = if splitter == Splitter::CompassTime {
            -8.0
        } else {
            -16.0
        };
        for by in [less, 24.0] {
            let (mut app, mut h) = settled();
            let before = current(&h, &app);
            assert_eq!(before, Layout::new(h.screen(), h.pixels_per_point()));
            drag_splitter(&mut h, &mut app, splitter, by);
            let after = current(&h, &app);
            check_moved(&before, &after, splitter, by);
            // Drawn there: each panel's scope placed at its new rect.
            for (id, rect) in [
                (crate::explore::MANIFOLD_VIEW, after.manifold_view),
                (crate::explore::FIGURE, after.figure),
                (crate::explore::trajectory::TRAJECTORY, after.trajectory),
                (crate::explore::COMPASS, after.compass),
                (crate::explore::time::TIME, after.time),
                (crate::explore::legend::LEGEND, after.legend),
            ] {
                assert_eq!(
                    app.keyboard.place_of(id).map(|p| p.rect),
                    Some(rect),
                    "{id}"
                );
            }
            // A fixed layout, today's before R-462, fails.
            let fixed = Layout::new(h.screen(), h.pixels_per_point());
            rejects("a fixed layout", || {
                check_moved(&before, &fixed, splitter, by)
            });
        }
    }
}

/// The least size of each panel and of the canvas, in `layout`, against its minimum: none under it.
pub(super) fn check_minimums(layout: &Layout) {
    let top_row = layout.bottom_row.min.y - layout.top_bar.max.y;
    for (what, size, min) in [
        (
            "Manifold view",
            layout.manifold_view.width(),
            MIN_MANIFOLD_W,
        ),
        ("canvas", layout.figure.width(), MIN_CANVAS_W),
        ("Trajectory", layout.trajectory.width(), MIN_TRAJECTORY_W),
        ("top row", top_row, MIN_TOP_H),
        ("bottom row", layout.bottom_row.height(), MIN_BOTTOM_H),
        ("compass", layout.compass.width(), MIN_COMPASS_W),
        ("Time", layout.time.width(), MIN_TIME_W),
        ("Legend", layout.legend.width(), MIN_LEGEND_W),
    ] {
        assert!(size >= min - 1e-3, "{what} {size} under its minimum {min}");
    }
}

/// A drag to the window's edge: the splitter, the way (−1 or 1), the panel squeezed, its size and its minimum.
type Stop = (Splitter, f32, &'static str, fn(&Layout) -> f32, f32);

#[test]
fn mock_layout_splitters_a_drag_past_a_minimum_stops_there() {
    // Each splitter dragged to the window's edge each way, and the panel or the canvas it squeezes at its minimum.
    let cases: [Stop; 10] = [
        (
            Splitter::ManifoldFigure,
            -1.0,
            "Manifold view",
            |l| l.manifold_view.width(),
            MIN_MANIFOLD_W,
        ),
        (
            Splitter::ManifoldFigure,
            1.0,
            "canvas",
            |l| l.figure.width(),
            MIN_CANVAS_W,
        ),
        (
            Splitter::FigureTrajectory,
            -1.0,
            "canvas",
            |l| l.figure.width(),
            MIN_CANVAS_W,
        ),
        (
            Splitter::FigureTrajectory,
            1.0,
            "Trajectory",
            |l| l.trajectory.width(),
            MIN_TRAJECTORY_W,
        ),
        (
            Splitter::TopBottom,
            -1.0,
            "top row",
            |l| l.bottom_row.min.y - l.top_bar.max.y,
            MIN_TOP_H,
        ),
        (
            Splitter::TopBottom,
            1.0,
            "bottom row",
            |l| l.bottom_row.height(),
            MIN_BOTTOM_H,
        ),
        (
            Splitter::CompassTime,
            -1.0,
            "compass",
            |l| l.compass.width(),
            MIN_COMPASS_W,
        ),
        (
            Splitter::CompassTime,
            1.0,
            "Time",
            |l| l.time.width(),
            MIN_TIME_W,
        ),
        (
            Splitter::TimeLegend,
            -1.0,
            "Time",
            |l| l.time.width(),
            MIN_TIME_W,
        ),
        (
            Splitter::TimeLegend,
            1.0,
            "Legend",
            |l| l.legend.width(),
            MIN_LEGEND_W,
        ),
    ];
    for (splitter, sign, what, size, min) in cases {
        let (mut app, mut h) = settled();
        let before = current(&h, &app);
        let from = on_handle(&before, splitter);
        let screen = h.screen();
        let to = if splitter.across() {
            pos2(if sign < 0.0 { 1.0 } else { screen.max.x - 1.0 }, from.y)
        } else {
            pos2(
                from.x,
                if sign < 0.0 {
                    screen.min.y + 1.0
                } else {
                    screen.max.y - 1.0
                },
            )
        };
        drag(&mut h, &mut app, from, to);
        let after = current(&h, &app);
        assert!(
            (size(&after) - min).abs() < 1e-3,
            "{splitter:?} toward {sign}: the {what} is {}, want its minimum {min}",
            size(&after)
        );
        check_minimums(&after);
        // A drag that stops short of the minimum moves by the drag: the stop is the minimum's, not a fixed travel.
        assert!(size(&before) > min + 1.0, "{what} starts above its minimum");
    }
    // A splitter that closes the canvas fails.
    let (_, h) = settled();
    let mut closed = Splits::default();
    closed.set(
        Splitter::ManifoldFigure,
        closed.get(Splitter::FigureTrajectory),
    );
    let closing = Layout::with_splits(h.screen(), h.pixels_per_point(), &closed);
    rejects("a splitter that closes the canvas", || {
        check_minimums(&closing)
    });
}

#[test]
fn mock_layout_splitters_the_range_holds_each_neighbour_at_its_minimum() {
    let l = Layout::new(headless().screen(), crate::capture::PIXELS_PER_POINT);
    let w = l.window;
    let figure_w = MIN_CANVAS_W + l.axis_y.width();
    assert_eq!(
        l.range(Splitter::ManifoldFigure),
        (w.min.x + MIN_MANIFOLD_W, l.trajectory.min.x - figure_w)
    );
    assert_eq!(
        l.range(Splitter::FigureTrajectory),
        (l.manifold_view.max.x + figure_w, w.max.x - MIN_TRAJECTORY_W)
    );
    assert_eq!(
        l.range(Splitter::TopBottom),
        (l.top_bar.max.y + MIN_TOP_H, l.footer.min.y - MIN_BOTTOM_H)
    );
    assert_eq!(
        l.range(Splitter::CompassTime),
        (w.min.x + MIN_COMPASS_W, l.legend.min.x - MIN_TIME_W)
    );
    assert_eq!(
        l.range(Splitter::TimeLegend),
        (l.compass.max.x + MIN_TIME_W, w.max.x - MIN_LEGEND_W)
    );
    // The fraction is of the window from its own origin: a window not at the screen's.
    let offset = Rect::from_min_size(pos2(100.0, 50.0), l.window.size());
    let o = Layout::with_splits(offset, crate::capture::PIXELS_PER_POINT, &Splits::default());
    for s in Splitter::ALL {
        let start = o.edge(s);
        let (min, size) = if s.across() {
            (offset.min.x, offset.width())
        } else {
            (offset.min.y, offset.height())
        };
        let f = o.dragged(s, start, 4.0);
        assert!((f - (start + 4.0 - min) / size).abs() < 1e-6, "{s:?}: {f}");
        assert!(
            (f - l.dragged(s, l.edge(s), 4.0)).abs() < 1e-6,
            "{s:?}: as at the origin"
        );
    }
    // Inside the range a drag lands where it is sent; at each end it stops; the fraction is of the window's width, or
    // its height down.
    for s in Splitter::ALL {
        let (lo, hi) = l.range(s);
        let size = if s.across() { w.width() } else { w.height() };
        let start = l.edge(s);
        let at = |delta: f32| l.dragged(s, start, delta) * size;
        assert!(
            (at(lo - start + 2.0) - (lo + 2.0)).abs() < 1e-3,
            "{s:?} inside"
        );
        assert!(
            (at(hi - start - 2.0) - (hi - 2.0)).abs() < 1e-3,
            "{s:?} inside"
        );
        assert!((at(lo - start) - lo).abs() < 1e-3, "{s:?} at its low end");
        assert!((at(hi - start) - hi).abs() < 1e-3, "{s:?} at its high end");
        assert!(
            (at(lo - start - 50.0) - lo).abs() < 1e-3,
            "{s:?} past its low end"
        );
        assert!(
            (at(hi - start + 50.0) - hi).abs() < 1e-3,
            "{s:?} past its high end"
        );
        rejects("a drag held at the far end", || {
            assert!((at(lo - start - 50.0) - hi).abs() < 1e-3)
        });
    }
}

#[test]
fn mock_layout_splitters_a_double_click_resets_that_splitter_only() {
    let (mut app, mut h) = settled();
    drag_splitter(&mut h, &mut app, Splitter::FigureTrajectory, 40.0);
    drag_splitter(&mut h, &mut app, Splitter::TimeLegend, -45.0);
    drag_splitter(&mut h, &mut app, Splitter::TopBottom, 20.0);
    let moved = app.splits;
    let defaults = Splits::default();
    for s in [
        Splitter::FigureTrajectory,
        Splitter::TimeLegend,
        Splitter::TopBottom,
    ] {
        assert_ne!(moved.get(s), defaults.get(s), "{s:?} moved");
    }
    let at = on_handle(&current(&h, &app), Splitter::TimeLegend);
    double_click(&mut h, &mut app, at);
    let reset = app.splits;
    assert_eq!(
        reset.get(Splitter::TimeLegend),
        defaults.get(Splitter::TimeLegend)
    );
    for s in Splitter::ALL
        .into_iter()
        .filter(|s| *s != Splitter::TimeLegend)
    {
        assert_eq!(reset.get(s), moved.get(s), "{s:?} left as it was");
    }
    let l = current(&h, &app);
    let default = Layout::new(h.screen(), h.pixels_per_point());
    assert_eq!(l.legend.min.x, default.legend.min.x);
    assert_ne!(l.trajectory.min.x, default.trajectory.min.x);
    // A double-click that reset every splitter, or none, fails.
    rejects("a reset of every splitter", || {
        assert_eq!(
            Splits::default().get(Splitter::FigureTrajectory),
            moved.get(Splitter::FigureTrajectory)
        )
    });
    rejects("no reset", || {
        assert_eq!(
            moved.get(Splitter::TimeLegend),
            defaults.get(Splitter::TimeLegend)
        )
    });
    // A single click moves nothing.
    let at = on_handle(&current(&h, &app), Splitter::FigureTrajectory);
    for events in crate::capture::click(at) {
        let _ = h.frame(&mut app, events);
    }
    let _ = h.frame(&mut app, Vec::new());
    assert_eq!(app.splits, reset);
}

#[test]
fn mock_layout_splitters_show_a_resize_cursor_and_are_no_keyboard_element() {
    for splitter in Splitter::ALL {
        let (mut app, mut h) = settled();
        let at = on_handle(&current(&h, &app), splitter);
        let _ = h.frame(&mut app, vec![Event::PointerMoved(at)]);
        let out = h.frame(&mut app, Vec::new());
        let want = if splitter.across() {
            CursorIcon::ResizeHorizontal
        } else {
            CursorIcon::ResizeVertical
        };
        assert_eq!(out.platform_output.cursor_icon, want, "{splitter:?}");
        // Off it, no resize cursor: the figure's centre.
        let centre = current(&h, &app).figure.center();
        let _ = h.frame(&mut app, vec![Event::PointerMoved(centre)]);
        let off = h.frame(&mut app, Vec::new()).platform_output.cursor_icon;
        assert_ne!(off, want);
        rejects("the cursor off the splitter", || assert_eq!(off, want));
        // No accessible node, no scope: a pointer control only (J6).
        assert!(Splitter::of_id(splitter.id()) == Some(splitter));
        assert!(app
            .keyboard
            .tree(app.view.mode)
            .get(splitter.name())
            .is_none());
    }
    // The handle lies across its boundary, along it.
    let l = Layout::new(headless().screen(), crate::capture::PIXELS_PER_POINT);
    for s in Splitter::ALL {
        let r = l.handle(s);
        let e = l.edge(s);
        let (lo, hi) = if s.across() {
            (r.min.x, r.max.x)
        } else {
            (r.min.y, r.max.y)
        };
        assert!(lo < e && e < hi, "{s:?}: {r:?} across {e}");
        assert!(
            (hi - lo - crate::layout::HANDLE).abs() < 1e-3,
            "{s:?}: {r:?} is the handle's width"
        );
        assert!(
            ((lo + hi) / 2.0 - e).abs() < 1e-3,
            "{s:?}: {r:?} centred on {e}"
        );
        assert_eq!(l.splitter_at(on_handle(&l, s)), Some(s));
    }
    // Along its boundary, each meeting the top row's bottom where that handle begins, never overlapping it.
    let across = l.handle(Splitter::TopBottom);
    assert_eq!(
        (across.min.x, across.max.x),
        (l.window.min.x, l.window.max.x)
    );
    for s in [Splitter::ManifoldFigure, Splitter::FigureTrajectory] {
        assert_eq!(l.handle(s).min.y, l.top_bar.max.y, "{s:?}");
        assert_eq!(l.handle(s).max.y, across.min.y, "{s:?}");
    }
    for s in [Splitter::CompassTime, Splitter::TimeLegend] {
        assert_eq!(l.handle(s).min.y, across.max.y, "{s:?}");
        assert_eq!(l.handle(s).max.y, l.footer.min.y, "{s:?}");
    }
    assert_eq!(l.splitter_at(l.figure.center()), None);
    assert_eq!(l.splitter_at(l.manifold_view.center()), None);
}

/// The focus ring's rects drawn by one more frame.
fn rings(h: &mut Headless, app: &mut App<MockSide>) -> Vec<Rect> {
    super::support::shapes(h, app)
        .into_iter()
        .filter_map(|s| match s {
            egui::Shape::Rect(r) if r.stroke.width == RING_WIDTH => Some(r.rect),
            _ => None,
        })
        .collect()
}

#[test]
fn mock_layout_splitters_the_ring_follows_a_resized_scope() {
    use crate::explore::trajectory::TRAJECTORY;
    let (mut app, mut h) = settled();
    app.view.focus.path = vec![TRAJECTORY.to_owned()];
    keys_on(&mut h, &mut app);
    let before = current(&h, &app).trajectory;
    assert_eq!(rings(&mut h, &mut app), vec![before]);
    drag_splitter(&mut h, &mut app, Splitter::FigureTrajectory, -50.0);
    // The drag hides the ring (R-464); the next key shows it on the scope's new rect.
    keys_on(&mut h, &mut app);
    let after = current(&h, &app).trajectory;
    assert_eq!(after.min.x, before.min.x - 50.0);
    let drawn = rings(&mut h, &mut app);
    assert_eq!(drawn, vec![after]);
    assert_eq!(
        app.view.focus.path,
        vec![TRAJECTORY.to_owned()],
        "the focus kept"
    );
    rejects("a ring left at the old rect", || {
        assert_eq!(drawn, vec![before])
    });
}

#[test]
fn mock_layout_splitters_a_pointer_on_or_dragging_a_splitter_hovers_no_figure_point() {
    let (mut app, mut h) = settled();
    let hover = |h: &mut Headless, app: &mut App<MockSide>, at: Pos2| {
        let _ = h.frame(app, vec![Event::PointerMoved(at)]);
        let _ = h.frame(app, Vec::new());
        app.snapshot().render.hover.at
    };
    let l = current(&h, &app);
    // On the figure | Trajectory handle, its half over the canvas: no hover; a little further in, the figure's.
    let on = on_handle(&l, Splitter::FigureTrajectory) - vec2(2.0, 0.0);
    assert!(l.figure.contains(on) && l.splitter_at(on).is_some());
    let on_it = hover(&mut h, &mut app, on);
    assert_eq!(on_it, None);
    let off = on - vec2(10.0, 0.0);
    let figure = hover(&mut h, &mut app, off);
    assert!(figure.is_some());
    rejects("the figure's hover", || assert_eq!(figure, None));
    // Dragging it past the canvas's minimum, the pointer over the canvas: still no hover, no SetField sent.
    let _ = hover(&mut h, &mut app, l.legend.center());
    let lines = app.console().len();
    let from = on_handle(&l, Splitter::FigureTrajectory);
    let into = pos2(l.figure.min.x + 100.0, l.figure.center().y);
    let press = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: NONE,
    };
    for events in [
        vec![Event::PointerMoved(from)],
        vec![press(from, true)],
        vec![Event::PointerMoved(into)],
        Vec::new(),
        Vec::new(),
    ] {
        let _ = h.frame(&mut app, events);
    }
    let held = current(&h, &app);
    assert!(
        !held.handle(Splitter::FigureTrajectory).contains(into),
        "the pointer off the held handle"
    );
    assert!(held.figure.contains(into));
    assert_eq!(app.snapshot().render.hover.at, None);
    assert_eq!(app.console().len(), lines, "no SetField while held");
    let _ = h.frame(&mut app, vec![press(into, false)]);
}

#[test]
fn mock_layout_splitters_a_reset_stops_where_a_neighbour_leaves_the_minimum() {
    // On the app: Figure | Trajectory dragged right to its end, Manifold | Figure right to its end, then Figure |
    // Trajectory double-clicked: it moves toward its default and stops with the canvas at its minimum.
    let (mut app, mut h) = settled();
    let screen = h.screen();
    for s in [Splitter::FigureTrajectory, Splitter::ManifoldFigure] {
        let from = on_handle(&current(&h, &app), s);
        drag(&mut h, &mut app, from, pos2(screen.max.x - 1.0, from.y));
    }
    let before = app.splits;
    let at = on_handle(&current(&h, &app), Splitter::FigureTrajectory);
    double_click(&mut h, &mut app, at);
    let l = current(&h, &app);
    assert!(
        (l.figure.width() - MIN_CANVAS_W).abs() < 1e-3,
        "canvas {}",
        l.figure.width()
    );
    check_minimums(&l);
    assert_eq!(
        app.splits.get(Splitter::ManifoldFigure),
        before.get(Splitter::ManifoldFigure)
    );
    let default = Layout::new(screen, h.pixels_per_point());
    // Toward the default as far as the canvas allows: at its range's low end, short of the default.
    let (lo, _) = l.range(Splitter::FigureTrajectory);
    assert!((l.edge(Splitter::FigureTrajectory) - lo).abs() < 1e-3);
    assert!(l.edge(Splitter::FigureTrajectory) > default.edge(Splitter::FigureTrajectory));
    // A reset to the raw default leaves the canvas under its minimum.
    let mut raw = before;
    raw.reset(Splitter::FigureTrajectory);
    let raw = Layout::with_splits(screen, h.pixels_per_point(), &raw);
    rejects("a reset to the raw default", || check_minimums(&raw));
}

#[test]
fn mock_layout_splitters_reset_holds_the_default_to_the_range() {
    let screen = headless().screen();
    let ppp = crate::capture::PIXELS_PER_POINT;
    let default = Layout::new(screen, ppp);
    for s in Splitter::ALL {
        let d = default.edge(s);
        // Inside the range: the default itself, bit for bit.
        let mut splits = Splits::default();
        splits.set(s, 0.5);
        default.reset(&default, s, &mut splits);
        assert_eq!(splits, Splits::default(), "{s:?}");
        // A layout whose range for `s` ends exactly at the default (inclusive), and one ending short of it: its high
        // end below the default for a splitter whose neighbour is to its right, its low end above it otherwise.
        let short = if matches!(s, Splitter::ManifoldFigure | Splitter::CompassTime) {
            -2.0
        } else {
            2.0
        };
        for (lo_at, want_default) in [(d, true), (d + short, false)] {
            let mut moved = Splits::default();
            let neighbour = match s {
                Splitter::ManifoldFigure => Splitter::FigureTrajectory,
                Splitter::FigureTrajectory => Splitter::ManifoldFigure,
                Splitter::CompassTime => Splitter::TimeLegend,
                Splitter::TimeLegend => Splitter::CompassTime,
                Splitter::TopBottom => continue,
            };
            // Put the neighbour so that `s`'s range ends at `lo_at` on the default's side.
            let gap = match s {
                Splitter::ManifoldFigure => MIN_CANVAS_W + default.axis_y.width(),
                Splitter::FigureTrajectory => -(MIN_CANVAS_W + default.axis_y.width()),
                Splitter::CompassTime => MIN_TIME_W,
                _ => -MIN_TIME_W,
            };
            moved.set(neighbour, (lo_at + gap) / screen.width());
            moved.set(s, 0.5);
            let l = Layout::with_splits(screen, ppp, &moved);
            let mut got = moved;
            l.reset(&default, s, &mut got);
            if want_default {
                assert_eq!(
                    got.get(s),
                    Splits::default().get(s),
                    "{s:?} at the range's end"
                );
            } else {
                let edge = Layout::with_splits(screen, ppp, &got).edge(s);
                assert!((edge - lo_at).abs() < 1e-3, "{s:?}: {edge}, want {lo_at}");
            }
            assert_eq!(
                got.get(neighbour),
                moved.get(neighbour),
                "{s:?}: only it moves"
            );
        }
    }
    // The top row's bottom, held by the top row's minimum: a window 837 points high, five under the least, where the
    // default leaves the top row under it.
    let short = Rect::from_min_size(pos2(0.0, 0.0), vec2(screen.width(), 837.0));
    let l = Layout::new(short, ppp);
    let mut splits = Splits::default();
    splits.set(Splitter::TopBottom, 0.6);
    let lay = Layout::with_splits(short, ppp, &splits);
    lay.reset(&l, Splitter::TopBottom, &mut splits);
    let (lo, hi) = lay.range(Splitter::TopBottom);
    let edge = Layout::with_splits(short, ppp, &splits).edge(Splitter::TopBottom);
    assert!(l.edge(Splitter::TopBottom) > hi || l.edge(Splitter::TopBottom) < lo);
    assert!((lo..=hi + 1.0).contains(&edge), "{edge} in {lo}..{hi}");
}

mod splitter_drags {
    use std::path::PathBuf;
    use std::sync::Arc;

    use crate::app::App;
    use crate::capture::{FORMAT, PIXELS_PER_POINT, SIZE};
    use crate::clock::TimeSource;
    use crate::explore::breadcrumb::{NAVIGATION, RING_WIDTH};
    use crate::explore::legend::LEGEND;
    use crate::explore::manifold_view::point;
    use crate::explore::time::TIME;
    use crate::explore::trajectory::TRAJECTORY;
    use crate::explore::{COMPASS, FIGURE, MANIFOLD_VIEW};
    use crate::headless::Headless;
    use crate::layout::{
        Placement, MIN_BOTTOM_H, MIN_CANVAS_W, MIN_COMPASS_W, MIN_LEGEND_W, MIN_MANIFOLD_W,
        MIN_TIME_W, MIN_TOP_H, MIN_TRAJECTORY_W,
    };
    use crate::mock::quads::{self, Quad};
    use crate::mock::MockEngine;
    use crate::settings::Store;
    use crate::side::{EngineSide, MockSide};
    use eframe::egui::{self, pos2, CursorIcon, Event, Key, Modifiers, PointerButton, Pos2, Rect};
    use engine::contract::canvas::Canvas;
    use engine::contract::interface::EngineInterface;
    use engine::contract::profile::Trace;
    use engine::contract::sample::Sample;
    use engine::contract::set_field::SetField;
    use engine::contract::sim_config::Latent;
    use engine::contract::snapshot::Snapshot;

    const NONE: Modifiers = Modifiers::NONE;
    /// Edges sit on whole physical pixels, 1/1.5 point at the capture's scale: half of that each way, and a little more.
    const TOL: f32 = 0.7;
    /// Verify: the field point under a fixed pixel, in chart coordinates.
    const CHART_TOL: f64 = 1e-9;

    /// Asserts that `check` panics: the check can fail.
    fn rejects(what: &str, check: impl FnOnce()) {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(check));
        assert!(
            outcome.is_err(),
            "the check passed on {what}, which it must reject"
        );
    }

    // ---------------------------------------------------------------------------------------------------------------------
    // A recording engine side: the mock's, every `SetField` the app sends kept.

    struct Recording {
        inner: MockSide,
        sent: Vec<SetField>,
    }

    impl EngineInterface for Recording {
        fn set_field(&mut self, edit: SetField) {
            self.sent.push(edit.clone());
            self.inner.engine().set_field(edit);
        }
        fn snapshot(&mut self) -> Snapshot {
            self.inner.engine().snapshot()
        }
        fn undo(&mut self) {
            self.inner.engine().undo();
        }
        fn redo(&mut self) {
            self.inner.engine().redo();
        }
    }

    impl EngineSide for Recording {
        type Engine = Recording;
        fn engine(&mut self) -> &mut Recording {
            self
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
            self.inner.compute_ic(ic, at)
        }
    }

    type Rig = (App<Recording>, Headless);

    fn side() -> Recording {
        Recording {
            inner: MockSide::new(MockEngine::frozen(), None),
            sent: Vec::new(),
        }
    }

    fn settle(h: &mut Headless, app: &mut App<Recording>) {
        for _ in 0..3 {
            let _ = h.frame(app, Vec::new());
        }
    }

    /// A GUI with no store, settled, the pointer resting in the Legend, off the figure.
    fn fresh() -> Rig {
        rig(App::new(side(), FORMAT))
    }

    /// A GUI whose settings are kept in the file at `path`, settled.
    fn stored(path: &PathBuf) -> Rig {
        rig(App::with_settings(side(), FORMAT, Store::at(path)))
    }

    fn rig(mut app: App<Recording>) -> Rig {
        let mut h = Headless::new(SIZE, PIXELS_PER_POINT);
        settle(&mut h, &mut app);
        let away = drawn(&app).legend.center();
        let _ = h.frame(&mut app, vec![Event::PointerMoved(away)]);
        settle(&mut h, &mut app);
        (app, h)
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = crate::tests::scratch_path::unique(
            None,
            format!("qa-m6-43-{}-{name}", std::process::id()),
        );
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a scratch directory");
        dir
    }

    // ---------------------------------------------------------------------------------------------------------------------
    // The panels, as drawn.

    /// The big scopes' rects as the app last placed them: where each panel is drawn and ringed.
    #[derive(Clone, Copy, Debug, PartialEq)]
    struct Panels {
        manifold: Rect,
        figure: Rect,
        trajectory: Rect,
        compass: Rect,
        time: Rect,
        legend: Rect,
    }

    fn drawn(app: &App<Recording>) -> Panels {
        let at = |id: &str| {
            app.keyboard
                .place_of(id)
                .unwrap_or_else(|| panic!("{id} is placed"))
                .rect
        };
        Panels {
            manifold: at(MANIFOLD_VIEW),
            figure: at(FIGURE),
            trajectory: at(TRAJECTORY),
            compass: at(COMPASS),
            time: at(TIME),
            legend: at(LEGEND),
        }
    }

    /// The five boundaries.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum B {
        ManifoldCanvas,
        CanvasTrajectory,
        TopBottom,
        CompassTime,
        TimeLegend,
    }

    const ALL: [B; 5] = [
        B::ManifoldCanvas,
        B::CanvasTrajectory,
        B::TopBottom,
        B::CompassTime,
        B::TimeLegend,
    ];

    impl B {
        fn across(self) -> bool {
            self != B::TopBottom
        }
    }

    impl Panels {
        /// Where boundary `b` is, in points: an `x`, or the bottom row's top `y`.
        fn edge(&self, b: B) -> f32 {
            match b {
                B::ManifoldCanvas => self.manifold.max.x,
                B::CanvasTrajectory => self.trajectory.min.x,
                B::TopBottom => self.compass.min.y,
                B::CompassTime => self.compass.max.x,
                B::TimeLegend => self.legend.min.x,
            }
        }

        /// A point on boundary `b`, halfway along it.
        fn on(&self, b: B) -> Pos2 {
            let top_row = (self.manifold.min.y + self.manifold.max.y) / 2.0;
            let bottom_row = (self.compass.min.y + self.compass.max.y) / 2.0;
            match b {
                B::ManifoldCanvas | B::CanvasTrajectory => pos2(self.edge(b), top_row),
                B::TopBottom => pos2(self.figure.center().x, self.edge(b)),
                B::CompassTime | B::TimeLegend => pos2(self.edge(b), bottom_row),
            }
        }

        /// The top row's height: from the top bar's bottom to the bottom row's top.
        fn top_row_h(&self) -> f32 {
            self.compass.min.y - self.manifold.min.y
        }

        fn bottom_row_h(&self) -> f32 {
            self.compass.height()
        }
    }

    fn press(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: NONE,
        }
    }

    /// A pointer drag from `from` to `to`, in four moves, released, then frames to settle.
    fn drag(h: &mut Headless, app: &mut App<Recording>, from: Pos2, to: Pos2) {
        let mut frames = vec![vec![Event::PointerMoved(from)], vec![press(from, true)]];
        for k in 1..=4 {
            frames.push(vec![Event::PointerMoved(
                from + (to - from) * (k as f32 / 4.0),
            )]);
        }
        frames.push(vec![press(to, false)]);
        for events in frames {
            let _ = h.frame(app, events);
        }
        settle(h, app);
    }

    /// A drag on boundary `b` by `by` points across it.
    fn drag_b(h: &mut Headless, app: &mut App<Recording>, b: B, by: f32) {
        let from = drawn(app).on(b);
        let to = if b.across() {
            pos2(from.x + by, from.y)
        } else {
            pos2(from.x, from.y + by)
        };
        drag(h, app, from, to);
    }

    /// A drag on boundary `b` to the window's edge, `toward_max` its right (bottom) or else its left (top): past every
    /// minimum.
    fn drag_far(h: &mut Headless, app: &mut App<Recording>, b: B, toward_max: bool) {
        let screen = h.screen();
        let from = drawn(app).on(b);
        let to = match (b.across(), toward_max) {
            (true, true) => pos2(screen.max.x - 1.0, from.y),
            (true, false) => pos2(screen.min.x + 1.0, from.y),
            (false, true) => pos2(from.x, screen.max.y - 1.0),
            (false, false) => pos2(from.x, screen.min.y + 1.0),
        };
        drag(h, app, from, to);
    }

    /// A double-click on boundary `b`: two clicks 0.05 s apart.
    fn double_click(h: &mut Headless, app: &mut App<Recording>, b: B) {
        let at = drawn(app).on(b);
        h.set_frame_step(0.05);
        for _ in 0..2 {
            for events in [
                vec![Event::PointerMoved(at)],
                vec![press(at, true)],
                vec![press(at, false)],
            ] {
                let _ = h.frame(app, events);
            }
        }
        h.set_frame_step(crate::headless::FRAME_S);
        settle(h, app);
    }

    // ---------------------------------------------------------------------------------------------------------------------
    // The checks.

    fn near(a: f32, b: f32, what: &str) {
        assert!((a - b).abs() <= TOL, "{what}: {a}, want {b}");
    }

    /// `after` is `before` with boundary `b` moved by `by` and no other boundary moved, the canvas taking the rest: what
    /// a panel gives up, the canvas gains, and the panels across the window still meet edge to edge.
    fn check_moved(before: &Panels, after: &Panels, b: B, by: f32) {
        near(
            after.edge(b),
            before.edge(b) + by,
            &format!("{b:?}: the boundary"),
        );
        for other in ALL.into_iter().filter(|o| *o != b) {
            near(
                after.edge(other),
                before.edge(other),
                &format!("{b:?} dragged: {other:?}"),
            );
        }
        let dw = after.figure.width() - before.figure.width();
        let dh = after.figure.height() - before.figure.height();
        match b {
            B::ManifoldCanvas => {
                near(dw, -by, "the canvas's width");
                near(dh, 0.0, "the canvas's height");
            }
            B::CanvasTrajectory => {
                near(dw, by, "the canvas's width");
                near(dh, 0.0, "the canvas's height");
            }
            B::TopBottom => {
                near(dh, by, "the canvas's height");
                near(dw, 0.0, "the canvas's width");
                near(
                    after.bottom_row_h(),
                    before.bottom_row_h() - by,
                    "the bottom row's height",
                );
            }
            B::CompassTime | B::TimeLegend => {
                near(dw, 0.0, "the canvas's width");
                near(dh, 0.0, "the canvas's height");
            }
        }
        // The rows tile the window: no gap or overlap opened by the drag.
        for p in [before, after] {
            near(
                p.figure.max.x,
                p.trajectory.min.x,
                "the canvas meets the Trajectory panel",
            );
            near(p.compass.max.x, p.time.min.x, "Compass meets Time");
            near(p.time.max.x, p.legend.min.x, "Time meets Legend");
            near(
                p.manifold.max.y,
                p.compass.min.y,
                "the top row meets the bottom row",
            );
        }
    }

    /// Every panel, and the canvas, at least its minimum.
    fn check_minimums(p: &Panels, what: &str) {
        for (size, min, name) in [
            (p.manifold.width(), MIN_MANIFOLD_W, "the Manifold view"),
            (p.figure.width(), MIN_CANVAS_W, "the canvas"),
            (
                p.trajectory.width(),
                MIN_TRAJECTORY_W,
                "the Trajectory panel",
            ),
            (p.top_row_h(), MIN_TOP_H, "the top row"),
            (p.bottom_row_h(), MIN_BOTTOM_H, "the bottom row"),
            (p.compass.width(), MIN_COMPASS_W, "Compass"),
            (p.time.width(), MIN_TIME_W, "Time"),
            (p.legend.width(), MIN_LEGEND_W, "Legend"),
        ] {
            assert!(
                size >= min - TOL,
                "{what}: {name} is {size} points, below its minimum {min}"
            );
        }
    }

    // ---------------------------------------------------------------------------------------------------------------------

    #[test]
    fn the_minimums_are_sizes() {
        // Each panel has a minimum, the canvas one too, so no splitter can close it.
        for m in [
            MIN_MANIFOLD_W,
            MIN_CANVAS_W,
            MIN_TRAJECTORY_W,
            MIN_TOP_H,
            MIN_BOTTOM_H,
            MIN_COMPASS_W,
            MIN_TIME_W,
            MIN_LEGEND_W,
        ] {
            assert!(m.is_finite() && m > 0.0, "a minimum {m}");
        }
        // 01_main.png's layout at the capture's size meets every minimum, so a fresh GUI starts within them.
        let (app, _h) = fresh();
        check_minimums(&drawn(&app), "the default layout");
    }

    #[test]
    fn a_drag_moves_each_boundary_by_the_drag_the_canvas_taking_the_rest() {
        for b in ALL {
            // Within the slack every default leaves above its minimums at 1440 × 900 points: the compass's is 8 points
            // since its least width became 346 (the "no plane drawn" line now names the map), the others' at least 20.
            let less = if b == B::CompassTime { -8.0_f32 } else { -12.0 };
            for by in [less, 12.0] {
                let (mut app, mut h) = fresh();
                let before = drawn(&app);
                drag_b(&mut h, &mut app, b, by);
                let after = drawn(&app);
                check_moved(&before, &after, b, by);
                // Control: a fixed layout: the drag moves nothing.
                rejects(&format!("a fixed layout ({b:?})"), || {
                    check_moved(&before, &before, b, by)
                });
                // Control: the drag moving another boundary along.
                let other = ALL[(ALL.iter().position(|o| *o == b).unwrap() + 1) % 5];
                let mut wrong = after;
                match other {
                    B::ManifoldCanvas => wrong.manifold.max.x += 5.0,
                    B::CanvasTrajectory => wrong.trajectory.min.x += 5.0,
                    B::TopBottom => wrong.compass.min.y += 5.0,
                    B::CompassTime => wrong.compass.max.x += 5.0,
                    B::TimeLegend => wrong.legend.min.x += 5.0,
                }
                rejects(&format!("{b:?} moving {other:?} too"), || {
                    check_moved(&before, &wrong, b, by)
                });
            }
        }
    }

    #[test]
    fn a_drag_past_a_minimum_stops_there() {
        // For each boundary and each way, the panel it squeezes: (boundary, toward max, its size, its minimum).
        type Size = fn(&Panels) -> f32;
        let cases: [(B, bool, Size, f32, &str); 10] = [
            (
                B::ManifoldCanvas,
                false,
                |p| p.manifold.width(),
                MIN_MANIFOLD_W,
                "the Manifold view",
            ),
            (
                B::ManifoldCanvas,
                true,
                |p| p.figure.width(),
                MIN_CANVAS_W,
                "the canvas",
            ),
            (
                B::CanvasTrajectory,
                false,
                |p| p.figure.width(),
                MIN_CANVAS_W,
                "the canvas",
            ),
            (
                B::CanvasTrajectory,
                true,
                |p| p.trajectory.width(),
                MIN_TRAJECTORY_W,
                "the Trajectory panel",
            ),
            (
                B::TopBottom,
                false,
                |p| p.top_row_h(),
                MIN_TOP_H,
                "the top row",
            ),
            (
                B::TopBottom,
                true,
                |p| p.bottom_row_h(),
                MIN_BOTTOM_H,
                "the bottom row",
            ),
            (
                B::CompassTime,
                false,
                |p| p.compass.width(),
                MIN_COMPASS_W,
                "Compass",
            ),
            (B::CompassTime, true, |p| p.time.width(), MIN_TIME_W, "Time"),
            (B::TimeLegend, false, |p| p.time.width(), MIN_TIME_W, "Time"),
            (
                B::TimeLegend,
                true,
                |p| p.legend.width(),
                MIN_LEGEND_W,
                "Legend",
            ),
        ];
        for (b, toward_max, size, min, name) in cases {
            let (mut app, mut h) = fresh();
            drag_far(&mut h, &mut app, b, toward_max);
            let after = drawn(&app);
            check_minimums(&after, &format!("{b:?} dragged to the window's edge"));
            // It stopped at the minimum, not short of it.
            near(size(&after), min, &format!("{b:?}: {name} at its minimum"));
        }
        // The canvas squeezed from both sides in turn keeps its minimum.
        let (mut app, mut h) = fresh();
        drag_far(&mut h, &mut app, B::CanvasTrajectory, false);
        drag_far(&mut h, &mut app, B::ManifoldCanvas, true);
        let squeezed = drawn(&app);
        check_minimums(&squeezed, "the canvas squeezed from both sides");
        near(
            squeezed.figure.width(),
            MIN_CANVAS_W,
            "the canvas at its minimum",
        );
        // Control: a splitter that closes the canvas.
        let mut closed = squeezed;
        closed.trajectory.min.x = closed.manifold.max.x;
        closed.figure.max.x = closed.figure.min.x;
        rejects("a splitter that closes the canvas", || {
            check_minimums(&closed, "closed")
        });
        // Control: a fixed layout passes the minimums but does not stop at one.
        let (fixed, _h) = fresh();
        rejects("a fixed layout (no drag stops at a minimum)", || {
            near(drawn(&fixed).manifold.width(), MIN_MANIFOLD_W, "fixed")
        });
    }

    #[test]
    fn a_double_click_resets_that_splitter_only() {
        let (defaults, _h) = fresh();
        let defaults = drawn(&defaults);
        for b in ALL {
            let (mut app, mut h) = fresh();
            // Every boundary moved, each within its slack.
            for (o, by) in [
                (B::ManifoldCanvas, -12.0),
                (B::CanvasTrajectory, 30.0),
                (B::TopBottom, 20.0),
                (B::CompassTime, -40.0),
                (B::TimeLegend, 60.0),
            ] {
                drag_b(&mut h, &mut app, o, by);
            }
            let moved = drawn(&app);
            for o in ALL {
                assert!(
                    (moved.edge(o) - defaults.edge(o)).abs() > 5.0,
                    "{o:?} moved off its default"
                );
            }
            double_click(&mut h, &mut app, b);
            let after = drawn(&app);
            let check = |p: &Panels| {
                near(
                    p.edge(b),
                    defaults.edge(b),
                    &format!("{b:?} back at its default"),
                );
                for o in ALL.into_iter().filter(|o| *o != b) {
                    near(
                        p.edge(o),
                        moved.edge(o),
                        &format!("{b:?} reset: {o:?} left where it was"),
                    );
                }
            };
            check(&after);
            // The double-click is the GUI's own: no SetField, no history(reset is not undoable).
            // Controls: a splitter that does not reset, and a reset of every splitter.
            rejects(&format!("{b:?} not reset"), || check(&moved));
            rejects(
                &format!("{b:?}'s double-click resetting every splitter"),
                || check(&defaults),
            );
        }
    }

    #[test]
    fn a_double_click_never_takes_a_panel_or_the_canvas_below_its_minimum() {
        // "each panel, and the canvas, must have a minimum size no splitter passes"; "so no splitter
        // can close it". A neighbour dragged into the space the reset splitter's default needs: the reset may go no further
        // than the minimum lets it, toward its default, and moves no other splitter.
        let (defaults, _h) = fresh();
        let defaults = drawn(&defaults);
        let cases = [
            ResetCase {
                first: (B::CanvasTrajectory, true),
                second: (B::ManifoldCanvas, true),
                reset: B::CanvasTrajectory,
                size: |p| p.figure.width(),
                min: MIN_CANVAS_W,
                name: "the canvas",
            },
            ResetCase {
                first: (B::ManifoldCanvas, false),
                second: (B::CanvasTrajectory, false),
                reset: B::ManifoldCanvas,
                size: |p| p.figure.width(),
                min: MIN_CANVAS_W,
                name: "the canvas",
            },
            ResetCase {
                first: (B::TimeLegend, true),
                second: (B::CompassTime, true),
                reset: B::TimeLegend,
                size: |p| p.time.width(),
                min: MIN_TIME_W,
                name: "Time",
            },
            ResetCase {
                first: (B::CompassTime, false),
                second: (B::TimeLegend, false),
                reset: B::CompassTime,
                size: |p| p.time.width(),
                min: MIN_TIME_W,
                name: "Time",
            },
        ];
        // Every case is run and its outcome kept, so a failure names them all.
        let mut failed = Vec::new();
        for case in cases {
            let (mut app, mut h) = fresh();
            drag_far(&mut h, &mut app, case.first.0, case.first.1);
            drag_far(&mut h, &mut app, case.second.0, case.second.1);
            let moved = drawn(&app);
            check_minimums(&moved, "before the reset");
            double_click(&mut h, &mut app, case.reset);
            let after = drawn(&app);
            let what = format!(
                "{:?} reset beside {:?} at its far end",
                case.reset, case.second.0
            );
            let check = |after: &Panels| {
                check_minimums(after, &what);
                // As near its default as the minimum lets it: at the minimum.
                near(
                    (case.size)(after),
                    case.min,
                    &format!("{what}: {}", case.name),
                );
                for o in ALL.into_iter().filter(|o| *o != case.reset) {
                    near(
                        after.edge(o),
                        moved.edge(o),
                        &format!("{what}: {o:?} left where it was"),
                    );
                }
            };
            // Control: the splitter put at its default whatever its neighbour, the panel between under its minimum.
            let mut at_default = moved;
            let d = defaults.edge(case.reset);
            match case.reset {
                B::ManifoldCanvas => {
                    at_default.manifold.max.x = d;
                    at_default.figure.min.x = d + crate::layout::AXIS_Y_W;
                }
                B::CanvasTrajectory => {
                    at_default.trajectory.min.x = d;
                    at_default.figure.max.x = d;
                }
                B::CompassTime => {
                    at_default.compass.max.x = d;
                    at_default.time.min.x = d;
                }
                B::TimeLegend => {
                    at_default.legend.min.x = d;
                    at_default.time.max.x = d;
                }
                B::TopBottom => unreachable!(),
            }
            rejects(&format!("{what}: a reset that passes the minimum"), || {
                check(&at_default)
            });
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| check(&after)));
            if outcome.is_err() {
                failed.push(format!(
                    "{what}: {} is {} points, minimum {}",
                    case.name,
                    (case.size)(&after),
                    case.min
                ));
            }
        }
        assert!(
            failed.is_empty(),
            "a double-click passed a minimum: {failed:#?}"
        );
    }

    /// A reset scenario: `first` dragged to the window's edge (toward its max or not), then `second`, then `reset`
    /// double-clicked; `size` reads the panel between, whose minimum is `min`.
    struct ResetCase {
        first: (B, bool),
        second: (B, bool),
        reset: B,
        size: fn(&Panels) -> f32,
        min: f32,
        name: &'static str,
    }

    #[test]
    fn a_splitter_shows_a_resize_cursor() {
        // A splitter shows a resize cursor on hover.
        let (mut app, mut h) = fresh();
        for b in ALL {
            let at = drawn(&app).on(b);
            let _ = h.frame(&mut app, vec![Event::PointerMoved(at)]);
            let out = h.frame(&mut app, Vec::new());
            let want = if b.across() {
                [
                    CursorIcon::ResizeHorizontal,
                    CursorIcon::ResizeColumn,
                    CursorIcon::ResizeEast,
                    CursorIcon::ResizeWest,
                ]
            } else {
                [
                    CursorIcon::ResizeVertical,
                    CursorIcon::ResizeRow,
                    CursorIcon::ResizeNorth,
                    CursorIcon::ResizeSouth,
                ]
            };
            let got = out.platform_output.cursor_icon;
            assert!(want.contains(&got), "{b:?}: the cursor is {got:?}");
        }
        // Control: inside the canvas, away from every boundary, no resize cursor.
        let mid = drawn(&app).figure.center();
        let _ = h.frame(&mut app, vec![Event::PointerMoved(mid)]);
        let got = h.frame(&mut app, Vec::new()).platform_output.cursor_icon;
        rejects("the canvas's middle", || {
            assert!(
                matches!(
                    got,
                    CursorIcon::ResizeHorizontal | CursorIcon::ResizeVertical
                ),
                "{got:?}"
            )
        });
    }

    /// The rings drawn in one more frame after an unbound key, which shows the ring and acts on nothing.
    fn rings(h: &mut Headless, app: &mut App<Recording>) -> Vec<Rect> {
        let key = |pressed| Event::Key {
            key: Key::F12,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: NONE,
        };
        let _ = h.frame(app, vec![key(true)]);
        let _ = h.frame(app, vec![key(false)]);
        let out = h.frame(app, Vec::new());
        let mut flat = Vec::new();
        fn flatten(shape: &egui::Shape, out: &mut Vec<egui::Shape>) {
            match shape {
                egui::Shape::Vec(v) => v.iter().for_each(|s| flatten(s, out)),
                other => out.push(other.clone()),
            }
        }
        for c in &out.shapes {
            flatten(&c.shape, &mut flat);
        }
        flat.into_iter()
            .filter_map(|s| match s {
                egui::Shape::Rect(r)
                    if r.stroke.width == RING_WIDTH && r.stroke.color == NAVIGATION =>
                {
                    Some(r.rect)
                }
                _ => None,
            })
            .collect()
    }

    /// The ring hugs `rect`: within a few points of it on every side, inside or out.
    fn check_ring_on(rings: &[Rect], rect: Rect, what: &str) {
        assert_eq!(rings.len(), 1, "{what}: rings {rings:?}");
        let ring = rings[0];
        let slack = RING_WIDTH + 3.0;
        assert!(
            rect.expand(slack).contains_rect(ring) && ring.expand(slack).contains_rect(rect),
            "{what}: the ring {ring:?} is not on {rect:?}"
        );
    }

    #[test]
    fn the_ring_follows_a_resized_scope() {
        // The scope tree is unchanged, the ring following each scope's new rect. Tab from the start to each
        // resized scope, drag the boundary, and the ring is on the scope's new rect.
        for (scope, b, by) in [
            (FIGURE, B::CanvasTrajectory, 40.0_f32),
            (MANIFOLD_VIEW, B::ManifoldCanvas, -15.0),
            (LEGEND, B::TimeLegend, -80.0),
        ] {
            let (mut app, mut h) = fresh();
            let tab = |pressed| Event::Key {
                key: Key::Tab,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: NONE,
            };
            let mut reached = false;
            for _ in 0..30 {
                let _ = h.frame(&mut app, vec![tab(true)]);
                let _ = h.frame(&mut app, vec![tab(false)]);
                if app.view.focus.path.last().is_some_and(|id| id == scope) {
                    reached = true;
                    break;
                }
            }
            assert!(reached, "Tab reaches {scope}: {:?}", app.view.focus.path);
            let before = app.keyboard.place_of(scope).expect("placed").rect;
            check_ring_on(&rings(&mut h, &mut app), before, &format!("{scope} before"));
            drag_b(&mut h, &mut app, b, by);
            let after = app.keyboard.place_of(scope).expect("placed").rect;
            assert!(
                (after.width() - before.width()).abs() > 10.0,
                "{scope} resized"
            );
            let seen = rings(&mut h, &mut app);
            check_ring_on(&seen, after, &format!("{scope} after {b:?}"));
            // Control: a ring left on the scope's old rect.
            rejects(&format!("a ring left on {scope}'s old rect"), || {
                check_ring_on(&seen, before, "old")
            });
        }
    }

    // ---------------------------------------------------------------------------------------------------------------------
    // Remembered and reset.

    /// Moves every boundary, each within its slack.
    fn change(h: &mut Headless, app: &mut App<Recording>) {
        for (b, by) in [
            (B::ManifoldCanvas, -14.0),
            (B::CanvasTrajectory, 50.0),
            (B::TopBottom, 25.0),
            (B::CompassTime, -70.0),
            (B::TimeLegend, 100.0),
        ] {
            drag_b(h, app, b, by);
        }
    }

    fn check_same_layout(a: &Panels, b: &Panels, what: &str) {
        for x in ALL {
            near(a.edge(x), b.edge(x), &format!("{what}: {x:?}"));
        }
        for (r, s, name) in [
            (a.figure, b.figure, "the canvas"),
            (a.trajectory, b.trajectory, "Trajectory"),
            (a.time, b.time, "Time"),
        ] {
            near(r.width(), s.width(), &format!("{what}: {name}'s width"));
            near(r.height(), s.height(), &format!("{what}: {name}'s height"));
        }
    }

    /// What the contract holds that a layout change must leave alone (gui_state_contract §2: the layout is never the
    /// contract's).
    fn contract(app: &App<Recording>) -> (String, String, String) {
        let s = app.snapshot();
        (
            format!("{:?}", s.sim),
            format!("{:?}", s.render),
            format!("{:?}", s.history),
        )
    }

    #[test]
    fn a_layout_saved_comes_back_in_a_new_gui() {
        let dir = scratch("remembered");
        let path = dir.join("gui_settings.json");
        let (left, sent) = {
            let (mut app, mut h) = stored(&path);
            let held = contract(&app);
            let sent_before = app.side().sent.len();
            change(&mut h, &mut app);
            // Never the contract: no SetField, the state and its history as they were.
            assert_eq!(
                app.side().sent.len(),
                sent_before,
                "a drag sent {:?}",
                &app.side().sent[sent_before..]
            );
            assert_eq!(contract(&app), held, "a drag reached the contract");
            (drawn(&app), app.side().sent.len())
        };
        let _ = sent;
        let (defaults, _h) = fresh();
        let defaults = drawn(&defaults);
        for b in ALL {
            assert!((left.edge(b) - defaults.edge(b)).abs() > 5.0, "{b:?} moved");
        }
        let (again, _h) = stored(&path);
        check_same_layout(&drawn(&again), &left, "a new GUI on the same settings");
        // Control: a GUI that forgets the layout: one started with no store.
        rejects("a GUI that forgets the layout", || {
            check_same_layout(&defaults, &left, "forgot")
        });
        // And a second restart, with no drag between, still has it.
        drop(again);
        let (third, _h) = stored(&path);
        check_same_layout(&drawn(&third), &left, "a third GUI");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Clicks the drawn element named exactly `name`, read from one more frame's AccessKit names.
    fn click_named(h: &mut Headless, app: &mut App<Recording>, name: &str) {
        let out = h.frame(app, Vec::new());
        let names = h.names(&out);
        let ppp = f64::from(PIXELS_PER_POINT);
        let r = names
            .iter()
            .filter(|n| n.name == name)
            .find_map(|n| n.rect)
            .unwrap_or_else(|| {
                panic!(
                    "`{name}` drawn: {:?}",
                    names.iter().map(|n| &n.name).collect::<Vec<_>>()
                )
            });
        let at = pos2(
            ((r[0] + r[2]) / 2.0 / ppp) as f32,
            ((r[1] + r[3]) / 2.0 / ppp) as f32,
        );
        for events in [
            vec![Event::PointerMoved(at)],
            vec![press(at, true)],
            vec![press(at, false)],
        ] {
            let _ = h.frame(app, events);
        }
        settle(h, app);
    }

    #[test]
    fn view_reset_layout_restores_every_default_and_is_saved() {
        let dir = scratch("reset");
        let path = dir.join("gui_settings.json");
        let (defaults, _h) = fresh();
        let defaults = drawn(&defaults);
        {
            let (mut app, mut h) = stored(&path);
            change(&mut h, &mut app);
            let moved = drawn(&app);
            rejects("a layout left moved", || {
                check_same_layout(&moved, &defaults, "moved")
            });
            let held = contract(&app);
            let sent_before = app.side().sent.len();
            click_named(&mut h, &mut app, "View");
            click_named(&mut h, &mut app, "reset layout");
            check_same_layout(&drawn(&app), &defaults, "View › reset layout");
            // The GUI's own: no SetField, no history entry, so no undo brings the layout back.
            assert_eq!(
                app.side().sent.len(),
                sent_before,
                "reset layout sent {:?}",
                &app.side().sent[sent_before..]
            );
            assert_eq!(contract(&app), held, "reset layout reached the contract");
        }
        // Saved: a new GUI on the same settings starts at the defaults.
        let (again, _h) = stored(&path);
        check_same_layout(&drawn(&again), &defaults, "a new GUI after reset layout");
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ---------------------------------------------------------------------------------------------------------------------
    // The re-frame.

    /// The figure point `(s, t)` the app reports under pixel `p`: the contract's hover with the pointer resting there.
    fn hover_at(h: &mut Headless, app: &mut App<Recording>, p: Pos2) -> [f64; 2] {
        let _ = h.frame(app, vec![Event::PointerMoved(p)]);
        settle(h, app);
        app.snapshot()
            .render
            .hover
            .at
            .unwrap_or_else(|| panic!("a hover at {p:?}"))
    }

    /// The chart point of the figure point `st` on the app's plane.
    fn chart(app: &App<Recording>, st: [f64; 2]) -> Latent {
        point(&app.snapshot().sim.plane, st[0], st[1])
    }

    fn check_same_chart(a: &Latent, b: &Latent, what: &str) {
        for (x, y) in a.iter().zip(b) {
            assert!((x - y).abs() <= CHART_TOL, "{what}: {a:?} → {b:?}");
        }
    }

    /// The figure's map from screen points to `(s, t)`, `s = s0 + x·ds`, `t = t0 + y·dt`, read from the hover at two
    /// pixels of the canvas `c`.
    fn map_of(h: &mut Headless, app: &mut App<Recording>, c: Rect) -> [f64; 4] {
        let (p, q) = (
            pos2(c.min.x + 0.25 * c.width(), c.min.y + 0.25 * c.height()),
            pos2(c.min.x + 0.75 * c.width(), c.min.y + 0.75 * c.height()),
        );
        let (a, b) = (hover_at(h, app, p), hover_at(h, app, q));
        let ds = (b[0] - a[0]) / f64::from(q.x - p.x);
        let dt = (b[1] - a[1]) / f64::from(q.y - p.y);
        [
            a[0] - ds * f64::from(p.x),
            ds,
            a[1] - dt * f64::from(p.y),
            dt,
        ]
    }

    /// The span `[s0, t0, s1, t1]` of canvas `c` under `map`.
    fn span_of(map: [f64; 4], c: Rect) -> [f64; 4] {
        let s = |x: f32| map[0] + map[1] * f64::from(x);
        let t = |y: f32| map[2] + map[3] * f64::from(y);
        [s(c.min.x), t(c.max.y), s(c.max.x), t(c.min.y)]
    }

    /// The integrated quads `b` keep `a`'s, every one; each added quad lies over `new` and not over `old`, the newly
    /// exposed area's; and `b`'s quads cover the whole of `new` (the view shows no hole).
    fn check_quads(a: &[Quad], b: &[Quad], old: Quad, new: Quad) {
        for q in a {
            assert!(b.contains(q), "the integrated quad {q:?} was dropped");
        }
        let added: Vec<&Quad> = b.iter().filter(|q| !a.contains(q)).collect();
        for q in &added {
            assert!(quads::overlaps(q, &new), "{q:?} is not over the canvas");
            assert!(
                !quads::overlaps(q, &old),
                "{q:?} was over the old canvas: re-integrated"
            );
        }
        for i in 0..=20 {
            for j in 0..=20 {
                let u = new[0] + (new[2] - new[0]) * (0.001 + 0.998 * f64::from(i) / 20.0);
                let v = new[1] + (new[3] - new[1]) * (0.001 + 0.998 * f64::from(j) / 20.0);
                assert!(
                    b.iter()
                        .any(|q| q[0] <= u && u <= q[2] && q[1] <= v && v <= q[3]),
                    "({u}, {v}) of the canvas is covered by no quad"
                );
            }
        }
    }

    #[test]
    fn a_wider_canvas_is_reframed_never_reintegrated() {
        // Each boundary that widens or heightens the canvas, by a drag within its slack.
        for (b, by) in [
            (B::CanvasTrajectory, 80.0_f32),
            (B::ManifoldCanvas, -16.0),
            (B::TopBottom, 40.0),
        ] {
            let (mut app, mut h) = fresh();
            let c0 = drawn(&app).figure;
            // Pixels well inside the canvas, which stay inside it.
            let pixels: Vec<Pos2> = [(0.3, 0.3), (0.5, 0.5), (0.7, 0.2), (0.2, 0.8), (0.9, 0.6)]
                .iter()
                .map(|(x, y)| pos2(c0.min.x + x * c0.width(), c0.min.y + y * c0.height()))
                .collect();
            let before: Vec<Latent> = pixels
                .iter()
                .map(|p| {
                    let st = hover_at(&mut h, &mut app, *p);
                    chart(&app, st)
                })
                .collect();
            let map0 = map_of(&mut h, &mut app, c0);
            let away = drawn(&app).legend.center();
            let _ = h.frame(&mut app, vec![Event::PointerMoved(away)]);
            settle(&mut h, &mut app);
            let quads0 = app.side().inner.engine().integrated().to_vec();
            assert!(!quads0.is_empty(), "the mock integrated the canvas's quads");
            let sent0 = app.side().sent.len();
            let held = contract(&app);

            drag_b(&mut h, &mut app, b, by);

            // No SetField: nothing sent during the drag, the state and its history as they were.
            let sent: Vec<SetField> = app.side().sent[sent0..].to_vec();
            let no_set_field =
                |sent: &[SetField]| assert!(sent.is_empty(), "{b:?}: the resize sent {sent:?}");
            no_set_field(&sent);
            assert_eq!(
                contract(&app),
                held,
                "{b:?}: the resize reached the contract"
            );
            let quads1 = app.side().inner.engine().integrated().to_vec();
            let c1 = drawn(&app).figure;
            assert!(
                c1.width() * c1.height() > c0.width() * c0.height() + 100.0,
                "{b:?}: the canvas grew"
            );

            // The same chart point under each fixed pixel, to 1e-9.
            let after: Vec<Latent> = pixels
                .iter()
                .map(|p| {
                    let st = hover_at(&mut h, &mut app, *p);
                    chart(&app, st)
                })
                .collect();
            for ((p, x), y) in pixels.iter().zip(&before).zip(&after) {
                check_same_chart(x, y, &format!("{b:?}: the point under {p:?}"));
            }
            // At the same scale everywhere on the canvas: the same map, the newly exposed strip read on it.
            let map1 = map_of(&mut h, &mut app, c1);
            let same_map = |m: [f64; 4]| {
                for k in 0..4 {
                    assert!(
                        (m[k] - map0[k]).abs() <= 1e-6 * map0[k].abs().max(1e-3),
                        "{b:?}: the map {m:?}, was {map0:?}"
                    );
                }
            };
            same_map(map1);
            // The newly exposed strip is drawn on the same map: the engine side covers it with quads (below). The hover
            // there is (M8): the GUI reads no figure point past the default figure rect yet, so it is not read here.
            // The quads: kept, and only the newly exposed area's added.
            let plane = app.snapshot().sim.plane.clone();
            let old = quads::view_of(&plane, span_of(map0, c0)).expect("the old view");
            let new = quads::view_of(&plane, span_of(map0, c1)).expect("the new view");
            check_quads(&quads0, &quads1, old, new);

            // Controls: a resize that sends a SetField; one that stretches the figure (the old span over the new
            // canvas); one that drops the integrated quads; one that re-integrates the view from scratch.
            let one = vec![crate::explore::hover_label::hover_edit(None)];
            rejects(&format!("{b:?}: a resize that sends a SetField"), || {
                no_set_field(&one)
            });
            let stretched = {
                let (sx, sy) = (
                    f64::from(c0.width() / c1.width()),
                    f64::from(c0.height() / c1.height()),
                );
                [map0[0], map0[1] * sx, map0[2], map0[3] * sy]
            };
            rejects(
                &format!("{b:?}: a resize that stretches the figure"),
                || same_map(stretched),
            );
            rejects(&format!("{b:?}: a resize that drops the quads"), || {
                check_quads(&quads0, &quads1[..quads1.len() / 2], old, new)
            });
            let redone: Vec<Quad> = quads0
                .iter()
                .map(|q| [q[0], q[1], q[2], q[3] + 1e-9])
                .chain(quads1.iter().copied())
                .collect();
            rejects(
                &format!("{b:?}: a resize that re-integrates the old view"),
                || check_quads(&quads0, &redone, old, new),
            );
        }
    }

    #[test]
    fn a_narrower_canvas_then_widened_back_integrates_nothing() {
        // A canvas narrowed shows less of the field at the same scale; widened back over what it showed, it needs nothing
        // new: the quads kept are redrawn, none computed again.
        let (mut app, mut h) = fresh();
        let c0 = drawn(&app).figure;
        let p = pos2(c0.min.x + 0.3 * c0.width(), c0.center().y);
        let st0 = hover_at(&mut h, &mut app, p);
        let away = drawn(&app).legend.center();
        let _ = h.frame(&mut app, vec![Event::PointerMoved(away)]);
        settle(&mut h, &mut app);
        let quads0 = app.side().inner.engine().integrated().to_vec();
        let sent0 = app.side().sent.len();
        drag_b(&mut h, &mut app, B::CanvasTrajectory, -200.0);
        let narrow = drawn(&app).figure;
        assert!(narrow.width() < c0.width() - 150.0, "narrowed");
        let quads_narrow = app.side().inner.engine().integrated().to_vec();
        assert_eq!(
            quads_narrow, quads0,
            "a narrower canvas integrated or dropped quads"
        );
        drag_b(&mut h, &mut app, B::CanvasTrajectory, 200.0);
        near(drawn(&app).figure.width(), c0.width(), "widened back");
        let quads1 = app.side().inner.engine().integrated().to_vec();
        assert_eq!(
            quads1, quads0,
            "a canvas widened back over what it showed integrated again"
        );
        assert_eq!(
            app.side().sent.len(),
            sent0,
            "the resizes sent {:?}",
            &app.side().sent[sent0..]
        );
        let st1 = hover_at(&mut h, &mut app, p);
        check_same_chart(
            &chart(&app, st0),
            &chart(&app, st1),
            "the point under the pixel",
        );
    }
}
