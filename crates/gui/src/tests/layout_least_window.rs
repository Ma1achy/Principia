//! `layout_least_window` (REQ-GUI-414; R-705, R-462 J2): at the window's least size the default splits give every panel
//! at least its minimum, at the display scales a window opens on, and so at every size above it; the window refuses
//! anything smaller; and the re-measured [`MIN_COMPASS_W`] and [`MIN_BOTTOM_H`] hold the compass's widest readouts, a
//! tilted Plücker line among them, whole in one view. Each check also runs on an outcome it must reject (R-176, through
//! `rejects`): the default row under its minimum at a size above the least, a window a point short of what a panel
//! needs, a window with no least size, and the compass under its minimums.

use std::cell::RefCell;

use eframe::egui::{self, pos2, FullOutput, Rect, Shape};
use engine::contract::sim_config::Plane;

use super::compass_support::{plane, settle, view};
use super::mock_layout_splitters::check_minimums;
use super::support::{click_scope, mock_app, rejects};
use crate::app::App;
use crate::capture::{PIXELS_PER_POINT, SIZE};
use crate::cli::mock::{dispatch, MEASURED_LEAST_WINDOW, WINDOW_SIZE};
use crate::explore::compass::{views, SLICE_BUTTON, TILT_BUTTON, TITLE};
use crate::explore::manifold_view::z0_edit;
use crate::explore::{COMPASS_JACOBI, COMPASS_PLUCKER, COMPASS_SHAPE, COMPASS_SLICE};
use crate::headless::Headless;
use crate::layout::{
    Layout, Splits, Splitter, LEAST_HEIGHTS, LEAST_WIDTHS, LEAST_WINDOW, MIN_BOTTOM_H,
    MIN_CANVAS_W, MIN_COMPASS_W, MIN_LEGEND_W, MIN_MANIFOLD_W, MIN_TIME_W, MIN_TOP_H,
    MIN_TRAJECTORY_W,
};
use crate::measure;
use crate::side::MockSide;

/// The scales a window opens on, pixels per point.
const SCALES: [f32; 7] = [1.0, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0];

/// A window `size` points in size, its corner at the origin.
fn window(size: [f32; 2]) -> Rect {
    Rect::from_min_max(pos2(0.0, 0.0), size.into())
}

/// The default layout of a window `[w, h]` pixels in size at `scale`.
fn default_at([w, h]: [u32; 2], scale: f32) -> Layout {
    Layout::new(window([w as f32 / scale, h as f32 / scale]), scale)
}

#[test]
fn layout_least_window_the_default_splits_meet_every_minimum() {
    assert_eq!(LEAST_WINDOW, [1412.0, 842.0]);
    for scale in SCALES {
        // The window's size is a whole number of pixels, the nearest to the least in points.
        let least = LEAST_WINDOW.map(|points| (points * scale).round() as u32);
        check_minimums(&default_at(least, scale));
        for dw in (0..120).step_by(3) {
            for dh in 0..120 {
                check_minimums(&default_at([least[0] + dw, least[1] + dh], scale));
            }
        }
    }
    // The size the review measured: the row there is 157.3 high.
    let review = Layout::new(window([1280.0, 720.0]), PIXELS_PER_POINT);
    assert!((review.bottom_row.height() - 157.3).abs() < 0.1);
    rejects(
        "the review's window, under the bottom row's minimum",
        || check_minimums(&review),
    );
    // Control: the default row, under its minimum, at a size above the least.
    let above = window([LEAST_WINDOW[0] + 40.0, LEAST_WINDOW[1] + 40.0]);
    let footer = Layout::new(above, 1.0).footer.min.y;
    let mut splits = Splits::default();
    splits.set(
        Splitter::TopBottom,
        (footer - MIN_BOTTOM_H + 1.0) / above.height(),
    );
    let under = Layout::with_splits(above, 1.0, &splits);
    assert!(under.bottom_row.height() < MIN_BOTTOM_H);
    rejects("the bottom row under its minimum", || {
        check_minimums(&under)
    });
    // The panels that bind: a point short of each one's own least, the rounding apart, is under its minimum. The compass
    // two points short: a point short, at 1407, its edge rounds up to 346 at 3 pixels per point.
    let wide = (MIN_COMPASS_W * 2160.0 / 531.0).ceil();
    rejects("a window two points too narrow for the compass", || {
        check_minimums(&Layout::new(window([wide - 2.0, LEAST_WINDOW[1]]), 3.0))
    });
    let low = too_low_for_the_top_row(MIN_TOP_H, 3.0);
    rejects("a window a point too low for the top row", || {
        check_minimums(&Layout::new(window([LEAST_WINDOW[0], low]), 3.0))
    });
}

/// The top row's height, snapped, in a window `h` points high at `scale`.
fn top_row(h: f32, scale: f32) -> f32 {
    let l = Layout::new(window([LEAST_WINDOW[0], h]), scale);
    l.bottom_row.min.y - l.top_bar.max.y
}

/// The tallest window, in whole pixels at `scale`, whose snapped top row is under `min`, found by stepping down a pixel
/// at a time from the unsnapped least: so the control is under the minimum by the layout's own snapping, whatever the
/// value, and within a point and a pixel of the least.
fn too_low_for_the_top_row(min: f32, scale: f32) -> f32 {
    let mut h = (min * 1350.0 / 977.0 * scale).ceil() / scale;
    while top_row(h, scale) >= min {
        h -= 1.0 / scale;
    }
    assert!(top_row(h, scale) < min);
    // The bottom row's edge snaps to a whole pixel, so the first window under is up to a pixel past a point short.
    assert!(
        (min * 1350.0 / 977.0) - h <= 1.0 + 1.0 / scale + 1e-3,
        "{h} is more than a point and a pixel under the least"
    );
    h
}

/// The control's window is under the minimum at the derived floor, at the value before this slack was settled and at
/// the value kept, at every scale: it does not depend on where a rounding lands.
#[test]
fn layout_least_window_the_too_low_window_is_under_at_any_minimum() {
    for min in [604.0, 606.0, 608.0] {
        for scale in SCALES {
            let h = too_low_for_the_top_row(min, scale);
            assert!(top_row(h, scale) < min, "{min} at {scale}: {h}");
        }
    }
    rejects("a window a pixel taller than the one found", || {
        let h = too_low_for_the_top_row(608.0, 3.0) + 1.0 / 3.0;
        assert!(top_row(h, 3.0) < 608.0, "not under");
    });
}

/// Asserts that a panel measured by `size` meets `min` in a window of `layout(least)`, and falls under it four points
/// shorter on `min`'s scale: `least` is this panel's own, neither under nor far over what it needs.
fn check_own_least(
    what: &str,
    least: f32,
    min: f32,
    layout: impl Fn(f32) -> Layout,
    size: fn(&Layout) -> f32,
) {
    let at = size(&layout(least));
    assert!(at >= min, "{what}: {at} at {least}, under {min}");
    let short = size(&layout(least * (min - 4.0) / min));
    assert!(short < min, "{what}: {short} short of {least}, still {min}");
}

#[test]
fn layout_least_window_each_panel_is_considered() {
    type Panel = (&'static str, f32, fn(&Layout) -> f32);
    let widths: [Panel; 6] = [
        ("Manifold view", MIN_MANIFOLD_W, |l| l.manifold_view.width()),
        ("canvas", MIN_CANVAS_W, |l| l.figure.width()),
        ("Trajectory", MIN_TRAJECTORY_W, |l| l.trajectory.width()),
        ("compass", MIN_COMPASS_W, |l| l.compass.width()),
        ("Time", MIN_TIME_W, |l| l.time.width()),
        ("Legend", MIN_LEGEND_W, |l| l.legend.width()),
    ];
    let by_width = |w: f32| Layout::new(window([w, LEAST_WINDOW[1]]), 1.0);
    for ((what, min, size), least) in widths.into_iter().zip(LEAST_WIDTHS) {
        check_own_least(what, least, min, by_width, size);
    }
    let heights: [Panel; 2] = [
        ("top row", MIN_TOP_H, |l| {
            l.bottom_row.min.y - l.top_bar.max.y
        }),
        ("bottom row", MIN_BOTTOM_H, |l| l.bottom_row.height()),
    ];
    let by_height = |h: f32| Layout::new(window([LEAST_WINDOW[0], h]), 1.0);
    for ((what, min, size), least) in heights.into_iter().zip(LEAST_HEIGHTS) {
        check_own_least(what, least, min, by_height, size);
    }
    // The window's least is the most any of them needs, the bottom row alone about 792 high.
    assert_eq!(
        LEAST_WIDTHS.into_iter().fold(0.0, f32::max),
        LEAST_WINDOW[0]
    );
    assert_eq!(
        LEAST_HEIGHTS.into_iter().fold(0.0, f32::max),
        LEAST_WINDOW[1]
    );
    const { assert!(LEAST_HEIGHTS[1] < LEAST_HEIGHTS[0]) };
    // Control: a window a panel's minimum over what it takes.
    rejects("a least far over what the panel needs", || {
        let (what, min, size) = widths[0];
        check_own_least(what, LEAST_WINDOW[0] + 400.0, min, by_width, size)
    });
    rejects("a least under what the panel needs", || {
        let (what, min, size) = widths[0];
        check_own_least(what, LEAST_WIDTHS[0] - 40.0, min, by_width, size)
    });
}

#[test]
fn layout_least_window_is_under_the_window_the_app_opens_at() {
    let opens = |size: [f32; 2]| {
        assert!(size[0] >= LEAST_WINDOW[0] && size[1] >= LEAST_WINDOW[1]);
    };
    opens(WINDOW_SIZE);
    rejects("a window that opens under the least", || {
        opens([WINDOW_SIZE[0], LEAST_WINDOW[1] - 1.0])
    });
}

/// The window's least inner size, as it is opened with no argument.
fn window_least() -> Option<egui::Vec2> {
    let seen = RefCell::new(None);
    let outcome = dispatch(&[], |_name, options, _creator| {
        *seen.borrow_mut() = Some(options.viewport.min_inner_size);
        Ok(())
    });
    assert_eq!(outcome, Ok(()));
    seen.into_inner().expect("no window opened")
}

/// Whether a window whose least inner size is `least` refuses to be `size`.
fn refused(least: Option<egui::Vec2>, size: [f32; 2]) -> bool {
    least.is_some_and(|least| size[0] < least.x || size[1] < least.y)
}

#[test]
fn layout_least_window_a_point_smaller_is_refused() {
    let least = window_least();
    assert_eq!(least, Some(LEAST_WINDOW.into()));
    let [w, h] = LEAST_WINDOW;
    assert!(!refused(least, LEAST_WINDOW));
    assert!(refused(least, [w - 1.0, h]));
    assert!(refused(least, [w, h - 1.0]));
    // Control: a window with no least size takes it.
    rejects("a window with no least size", || {
        assert!(refused(None, [w - 1.0, h]))
    });
    // The measured window keeps the app at the least beside the panel's strip.
    let (app, _) = measure::split(window(MEASURED_LEAST_WINDOW));
    assert_eq!(app.size(), LEAST_WINDOW.into());
}

/// The readout's widest cases: what it is, the plane, the view's button, and how its last line starts.
type Case = (&'static str, Plane, Option<&'static str>, &'static str);

/// A plane with no large angle in the frame of `q₀` and `μ₂`: the Plücker readout's widest, a tilted line whose pair has
/// the longest names and whose value has a sign and three decimals.
fn tilted_plucker() -> Plane {
    let mut p = plane(&view(20.0, -15.0, 10.0, 0.8), [0.1, -0.3, 0.25]);
    p.q1 = [0.0, 0.0, -0.7, 0.1, 0.0, 0.0, 0.1, 0.0];
    p.q2 = [0.0, 0.0, 0.1, 0.0, 0.1, 0.0, 0.0, 0.7];
    p
}

/// Just off the Shape sphere's pole: the physical readout's widest, a pair with a stretch in scientific form.
fn near_pole() -> Plane {
    let mut p = plane(&view(20.0, -15.0, 10.0, 0.8), [0.1, -0.3, 0.25]);
    p.z0 = [-1e-5, 0.5e-5, 0.3, -0.2, 0.5, 0.1, 0.0, 0.0];
    p
}

/// The compass's widest readouts. The line where no plane is drawn is the widest of all, in both modes.
fn cases() -> [Case; 5] {
    let vertical = plane(&view(90.0, 90.0, 0.0, 0.8), [0.1, -0.3, 0.25]);
    let tilted = plane(&view(20.0, -15.0, 10.0, 0.8), [0.1, -0.3, 0.25]);
    [
        ("tilt mode, no plane", vertical.clone(), None, "no plane"),
        (
            "slice mode, no plane",
            vertical,
            Some(COMPASS_SLICE),
            "no plane",
        ),
        (
            "Plücker",
            tilted_plucker(),
            Some(COMPASS_PLUCKER),
            "strongest",
        ),
        ("Jacobi", tilted, Some(COMPASS_JACOBI), "strongest"),
        ("Shape", near_pole(), Some(COMPASS_SHAPE), "strongest"),
    ]
}

/// The app on the mock at `p`, in the view `button` sets, at the capture's window in points, at `scale`.
fn compass_at(p: &Plane, button: Option<&str>, scale: f32) -> (App<MockSide>, Headless) {
    let size = SIZE.map(|pixels| (pixels as f32 / PIXELS_PER_POINT * scale) as u32);
    let (mut app, mut h) = (mock_app(), Headless::new(size, scale));
    let _ = h.frame(&mut app, Vec::new());
    app.set_field(z0_edit(p.z0));
    // The planes here are Lean each axis's (`compass_support::view`), its corner among them: the frame says so.
    app.set_field(crate::explore::manifold_view::frame_edit(
        super::support::LEAN_FRAME,
        Some((p.q1, p.q2)),
    ));
    let _ = h.frame(&mut app, Vec::new());
    settle(&mut h, &mut app);
    if let Some(button) = button {
        click_scope(&mut h, &mut app, button);
    }
    (app, h)
}

/// A frame with the compass `[w, h]` points in size, the column's bar settled, and the panel.
fn panel_at(h: &mut Headless, app: &mut App<MockSide>, [w, high]: [f32; 2]) -> (FullOutput, Rect) {
    let screen = h.screen();
    let footer = Layout::new(screen, h.pixels_per_point()).footer.min.y;
    app.splits.set(Splitter::CompassTime, w / screen.width());
    app.splits
        .set(Splitter::TopBottom, (footer - high) / screen.height());
    let _ = h.frame(app, Vec::new());
    let _ = h.frame(app, Vec::new());
    let output = h.frame(app, Vec::new());
    let panel = Layout::with_splits(screen, h.pixels_per_point(), &app.splits).compass;
    (output, panel)
}

/// The text in `panel` that starts with `start`, with the clip it is drawn in.
fn text_in(output: &FullOutput, panel: Rect, start: &str) -> Option<(Rect, Rect)> {
    output.shapes.iter().find_map(|c| match &c.shape {
        Shape::Text(t) if t.galley.text().starts_with(start) && panel.contains(t.pos) => {
            Some((t.galley.rect.translate(t.pos.to_vec2()), c.clip_rect))
        }
        _ => None,
    })
}

/// Asserts that the compass's title, its mode buttons and the readout's line starting `last` are whole in `panel`, in
/// one view: drawn, and inside the clip, which is inside the panel.
fn check_whole(output: &FullOutput, panel: Rect, last: &str, what: &str) {
    for start in [TITLE, TILT_BUTTON, SLICE_BUTTON, last] {
        let (text, clip) = text_in(output, panel, start)
            .unwrap_or_else(|| panic!("{what}: no `{start}` in {panel:?}"));
        assert!(
            clip.contains_rect(text) && panel.contains_rect(clip),
            "{what}: `{start}` at {text:?} in {clip:?}, in {panel:?}"
        );
    }
}

/// The compass's sizes in points that decide the readout, from the least the minimums allow: the least width, the cube
/// growing with the height to half that width and narrowing the column, then the widest the capture's window opens at.
/// A wider compass at the same height only widens the column.
fn panels() -> impl Iterator<Item = [f32; 2]> {
    let tallest = 197.0;
    let heights = (0..).map(|i| MIN_BOTTOM_H + i as f32);
    heights
        .take_while(move |high| *high <= tallest)
        .map(|high| [MIN_COMPASS_W, high])
        .chain([[354.0, MIN_BOTTOM_H], [354.0, tallest]])
}

#[test]
fn layout_least_window_the_minimums_hold_the_widest_readout() {
    // The Plücker case is the line the requirement names: tilted, off every axis pair.
    let line = views::readout(&views::plucker(&tilted_plucker()));
    assert!(line.contains("z_q0 × z_μ2") && !line.contains("1.000 ·"));
    for (what, p, button, last) in cases() {
        for scale in [1.0, PIXELS_PER_POINT, 2.0] {
            let (mut app, mut h) = compass_at(&p, button, scale);
            for size in panels() {
                let (output, panel) = panel_at(&mut h, &mut app, size);
                let what = format!("{what} at {size:?}, scale {scale}");
                check_whole(&output, panel, last, &what);
            }
        }
    }
}

#[test]
fn layout_least_window_the_compass_under_its_minimums_loses_the_readout() {
    let (what, p, button, last) = cases().into_iter().next().expect("a case");
    for (scale, sizes) in [
        (
            PIXELS_PER_POINT,
            vec![
                [240.0, 160.0],
                // Narrower, at a height where the taller cube wraps the line where no plane is drawn (measured: 320
                // wide loses it from 168 to 174 high at 1.5 pixels per point).
                [320.0, 170.0],
                // The readout has a row of slack under the least height (measured: whole
                // from 156 high at 1 and 1.5 pixels per point, 158 at 2).
                [MIN_COMPASS_W, 150.0],
            ],
        ),
        // Narrower and taller at 2 pixels per point (measured: 320 wide loses it from 164 to 176 high).
        (2.0, vec![[320.0, 176.0]]),
    ] {
        let (mut app, mut h) = compass_at(&p, button, scale);
        for size in sizes {
            let (output, panel) = panel_at(&mut h, &mut app, size);
            rejects(&format!("the compass at {size:?}, scale {scale}"), || {
                check_whole(&output, panel, last, what)
            });
        }
    }
}

#[test]
fn layout_least_window_the_readout_is_whole_at_the_least_window() {
    for (what, p, button, last) in cases() {
        let (mut app, mut h) = compass_at(&p, button, PIXELS_PER_POINT);
        h.set_size(LEAST_WINDOW.map(|points| (points * PIXELS_PER_POINT) as u32));
        app.splits = Splits::default();
        let _ = h.frame(&mut app, Vec::new());
        let _ = h.frame(&mut app, Vec::new());
        let output = h.frame(&mut app, Vec::new());
        let panel = Layout::new(h.screen(), PIXELS_PER_POINT).compass;
        check_whole(&output, panel, last, what);
    }
}

mod least_window {
    use std::cell::RefCell;

    use crate::app::App;
    use crate::capture::{PIXELS_PER_POINT, SIZE};
    use crate::cli::mock::{dispatch, MEASURED_LEAST_WINDOW, WINDOW_SIZE};
    use crate::explore::compass::{self, physical, views, SLICE_BUTTON, TILT_BUTTON, TITLE};
    use crate::explore::manifold_view::{basis_edit, z0_edit, Touch, View, PRESETS, SLICE_AXIS};
    use crate::explore::{
        COMPASS_JACOBI, COMPASS_PLUCKER, COMPASS_SHAPE, COMPASS_SLICE, COMPASS_TILT,
    };
    use crate::headless::Headless;
    use crate::layout::{
        Layout, Splits, Splitter, LEAST_WINDOW, MIN_BOTTOM_H, MIN_CANVAS_W, MIN_COMPASS_W,
        MIN_LEGEND_W, MIN_MANIFOLD_W, MIN_TIME_W, MIN_TOP_H, MIN_TRAJECTORY_W,
    };
    use crate::measure;
    use crate::mock::MockEngine;
    use crate::side::MockSide;
    use eframe::egui::{
        pos2, vec2, Event, FullOutput, PointerButton, Pos2, Rect, Shape, Vec2, ViewportBuilder,
    };
    use engine::contract::sim_config::{Latent, Plane};

    type Rig = (App<MockSide>, Headless);

    /// The display scales a window opens on, pixels per point: 100% to 300%, by the twentieth.
    fn scales() -> impl Iterator<Item = f32> {
        (20..=60).map(|k| k as f32 / 20.0)
    }

    /// The scales a platform offers, for the frames that cost more than arithmetic.
    const OFFERED: [f32; 7] = [1.0, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0];

    fn rejects(what: &str, check: impl FnOnce()) {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(check));
        assert!(
            outcome.is_err(),
            "the check passed on {what}, which it must reject"
        );
    }

    fn window(size: [f32; 2]) -> Rect {
        Rect::from_min_max(pos2(0.0, 0.0), size.into())
    }

    /// Minimums, read off `l`'s rects: every panel, the canvas apart from its axis strip, and both rows.
    fn check_minimums(l: &Layout, what: &str) {
        for (panel, size, min) in [
            ("Manifold view", l.manifold_view.width(), MIN_MANIFOLD_W),
            ("canvas", l.figure.width(), MIN_CANVAS_W),
            ("Trajectory", l.trajectory.width(), MIN_TRAJECTORY_W),
            ("compass", l.compass.width(), MIN_COMPASS_W),
            ("Time", l.time.width(), MIN_TIME_W),
            ("Legend", l.legend.width(), MIN_LEGEND_W),
            ("top row", l.bottom_row.min.y - l.top_bar.max.y, MIN_TOP_H),
            ("bottom row", l.bottom_row.height(), MIN_BOTTOM_H),
        ] {
            assert!(size >= min, "{what}: {panel} {size} under {min}");
        }
    }

    /// The default layout of a window `[w, h]` pixels in size at `scale`.
    fn default_at([w, h]: [u32; 2], scale: f32) -> Layout {
        Layout::new(window([w as f32 / scale, h as f32 / scale]), scale)
    }

    #[test]
    fn every_minimum_holds_from_the_least_up() {
        for scale in scales() {
            // The pixels a platform gives a window of the least size in points: the nearest whole number.
            let [lw, lh] = LEAST_WINDOW.map(|points| (points * scale).round() as u32);
            for w in (lw..lw + 48).chain((lw + 48..4000).step_by(53)) {
                for h in (lh..lh + 48).chain((lh + 48..2600).step_by(59)) {
                    check_minimums(&default_at([w, h], scale), &format!("{w}x{h} at {scale}"));
                }
            }
        }
        // The window as measured: 157.3 against 160.
        let measured = Layout::new(window([1280.0, 720.0]), PIXELS_PER_POINT);
        assert!(measured.bottom_row.height() < MIN_BOTTOM_H);
        rejects("the window of 1280 by 720", || {
            check_minimums(&measured, "1280 by 720")
        });
        // Control: above the least, the row under its minimum, by a split and not by the window.
        let above = window([LEAST_WINDOW[0] + 200.0, LEAST_WINDOW[1] + 200.0]);
        let foot = Layout::new(above, 1.0).footer.min.y;
        let mut splits = Splits::default();
        splits.set(
            Splitter::TopBottom,
            (foot - MIN_BOTTOM_H + 2.0) / above.height(),
        );
        rejects("the bottom row under its minimum, above the least", || {
            check_minimums(&Layout::with_splits(above, 1.0, &splits), "the row")
        });
        // The least is no size picked well clear: well under it each way a minimum goes.
        let [w, h] = LEAST_WINDOW;
        rejects("a window narrower than the least", || {
            check_minimums(&Layout::new(window([w - 9.0, h]), 1.0), "narrow")
        });
        rejects("a window lower than the least", || {
            check_minimums(&Layout::new(window([w, h - 9.0]), 1.0), "low")
        });
    }

    /// The viewport the app's window opens with, no argument given.
    fn opened() -> ViewportBuilder {
        let seen = RefCell::new(None);
        let outcome = dispatch(&[], |_, options, _| {
            *seen.borrow_mut() = Some(options.viewport);
            Ok(())
        });
        assert_eq!(outcome, Ok(()));
        seen.into_inner().expect("a window opened")
    }

    /// Asserts the viewport holds a window to the least size, and that it opens at or above it.
    fn check_refuses(viewport: &ViewportBuilder) {
        let least = viewport.min_inner_size.expect("a least size");
        let [w, h] = LEAST_WINDOW;
        assert_eq!(least, vec2(w, h));
        assert!(w - 1.0 < least.x && h - 1.0 < least.y);
        let size = viewport.inner_size.expect("a size");
        assert!(size.x >= least.x && size.y >= least.y, "{size:?}");
    }

    #[test]
    fn the_window_refuses_a_point_smaller() {
        check_refuses(&opened());
        const { assert!(WINDOW_SIZE[0] >= LEAST_WINDOW[0] && WINDOW_SIZE[1] >= LEAST_WINDOW[1]) };
        rejects("a window with no least size", || {
            check_refuses(&ViewportBuilder::default().with_inner_size(WINDOW_SIZE))
        });
        // The measured window leaves the app the same least, beside the panel's strip.
        let (app, _) = measure::split(window(MEASURED_LEAST_WINDOW));
        assert_eq!(app.size(), Vec2::from(LEAST_WINDOW));
    }

    /// A rig on the mock at the capture's window in points, at `scale`.
    fn rig(scale: f32) -> Rig {
        let size = SIZE.map(|pixels| (pixels as f32 / PIXELS_PER_POINT * scale) as u32);
        let mut app = App::new(
            MockSide::new(MockEngine::new(), None),
            crate::capture::FORMAT,
        );
        let mut h = Headless::new(size, scale);
        let _ = h.frame(&mut app, Vec::new());
        // The planes here are Lean each axis's (`tilted`), the widest readout its corner's line where no plane is drawn:
        // the slice frame says so, today's default being Tip as sheet.
        let frame = engine::contract::sim_config::SliceFrame {
            tilt_map: engine::contract::sim_config::TiltMap::Lean,
            ..app.snapshot().sim.slice.frame
        };
        app.set_field(crate::explore::manifold_view::frame_edit(frame, None));
        let _ = h.frame(&mut app, Vec::new());
        (app, h)
    }

    fn set_plane(h: &mut Headless, app: &mut App<MockSide>, p: &Plane) {
        app.set_field(z0_edit(p.z0));
        app.set_field(basis_edit((p.q1, p.q2)));
        let _ = h.frame(app, Vec::new());
        let _ = h.frame(app, Vec::new());
    }

    fn click(h: &mut Headless, app: &mut App<MockSide>, id: &str) {
        let at = app.keyboard.place_of(id).expect("placed").rect.center();
        for events in crate::capture::click(at) {
            let _ = h.frame(app, events);
        }
        let _ = h.frame(app, vec![Event::PointerGone]);
    }

    /// A frame with the compass `[w, high]` points in size, the column's bar settled, and the panel.
    fn panel_at(
        h: &mut Headless,
        app: &mut App<MockSide>,
        [w, high]: [f32; 2],
    ) -> (FullOutput, Rect) {
        let screen = h.screen();
        let foot = Layout::new(screen, h.pixels_per_point()).footer.min.y;
        app.splits.set(Splitter::CompassTime, w / screen.width());
        app.splits
            .set(Splitter::TopBottom, (foot - high) / screen.height());
        for _ in 0..3 {
            let _ = h.frame(app, Vec::new());
        }
        let output = h.frame(app, Vec::new());
        let panel = Layout::with_splits(screen, h.pixels_per_point(), &app.splits).compass;
        let size = panel.size();
        assert!(
            (size.x - w).abs() <= 1.0 && (size.y - high).abs() <= 1.0,
            "{size:?} for {w} by {high}"
        );
        (output, panel)
    }

    /// The text in `panel` starting with `start`, laid out, with the clip it is drawn in.
    fn text_in(output: &FullOutput, panel: Rect, start: &str) -> Option<(Rect, Rect)> {
        output.shapes.iter().find_map(|c| match &c.shape {
            Shape::Text(t) if t.galley.text().starts_with(start) && panel.contains(t.pos) => {
                Some((t.galley.rect.translate(t.pos.to_vec2()), c.clip_rect))
            }
            _ => None,
        })
    }

    /// Asserts that `text`, and the column above it, the title and the six buttons, show whole in `panel`, in one view.
    fn check_whole(output: &FullOutput, panel: Rect, text: &[String], what: &str) {
        let above = [
            TITLE,
            TILT_BUTTON,
            SLICE_BUTTON,
            "Cube",
            "Plücker",
            "Jacobi",
            "Shape",
        ];
        let above = above.iter().map(|s| s.to_string());
        for start in above.chain(text.iter().cloned()) {
            let (laid, clip) = text_in(output, panel, &start)
                .unwrap_or_else(|| panic!("{what}: no `{start}` in {panel:?}"));
            assert!(
                clip.contains_rect(laid) && panel.contains_rect(clip),
                "{what}: `{start}` at {laid:?} in {clip:?}, in {panel:?}"
            );
        }
    }

    /// The view `(τ₁, τ₂, γ)` in degrees, in the mock preset's frame.
    fn tilted(tau1: f64, tau2: f64, gamma: f64) -> View {
        let (a, b, d) = (PRESETS[0].0, PRESETS[0].1, SLICE_AXIS);
        View {
            preset: Some(0),
            a,
            b,
            d,
            x: d,
            y: d,
            scale: 0.8,
            tau1: tau1.to_radians(),
            tau2: tau2.to_radians(),
            gamma: gamma.to_radians(),
            map: engine::contract::sim_config::TiltMap::Lean,
        }
    }

    const START: Latent = [0.1, -0.3, 0.25, 0.2, -0.1, 0.3, -0.2, 0.05];

    fn plane_of(view: &View) -> Plane {
        let (q1, q2) = view.basis();
        Plane { z0: START, q1, q2 }
    }

    /// A basis with no zero component, from `seed`: its heading on no axis pair of any chart.
    fn scattered(seed: u64) -> Plane {
        let mut x = seed;
        let mut next = || {
            x = x
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            ((x >> 33) as f64 / (1u64 << 31) as f64 - 0.5) * 1.6
        };
        let q1: Latent = std::array::from_fn(|_| next());
        let q2: Latent = std::array::from_fn(|_| next());
        let z0: Latent = std::array::from_fn(|_| next());
        Plane { z0, q1, q2 }
    }

    /// The Shape sphere's pole, `r` off it, under a tilted plane.
    fn near_pole(r: f64) -> Plane {
        let mut p = plane_of(&tilted(20.0, -15.0, 10.0));
        p.z0 = [-r, 0.5 * r, 0.3, -0.2, 0.5, 0.1, 0.0, 0.0];
        p
    }

    /// Planes spanning what the readout can say: tilts to the corners where no plane is drawn, each sign, the cut itself, a
    /// turn of γ, headings off every axis pair, and the stretch of the sphere's pole at each decade.
    fn planes() -> Vec<Plane> {
        let mut all: Vec<Plane> = [
            (90.0, 90.0, 0.0),
            (-90.0, -90.0, 0.0),
            (90.0, -90.0, 0.0),
            (89.97, 89.97, 0.0),
            (20.0, -15.0, 10.0),
            (-45.0, 45.0, 179.0),
            (0.0, 0.0, 0.0),
        ]
        .iter()
        .map(|&(t1, t2, g)| plane_of(&tilted(t1, t2, g)))
        .collect();
        all.extend((1..=3).map(scattered));
        all.extend([0.0, 1e-13, 1e-9, 1e-5, 1e-3, 8.889e-3].map(near_pole));
        all
    }

    /// The compass's views, and the Cube view's two modes.
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Shown {
        CubeTilt,
        CubeSlice,
        Plucker,
        Jacobi,
        Shape,
    }

    const SHOWN: [Shown; 5] = [
        Shown::CubeTilt,
        Shown::CubeSlice,
        Shown::Plucker,
        Shown::Jacobi,
        Shown::Shape,
    ];

    fn show(h: &mut Headless, app: &mut App<MockSide>, shown: Shown) {
        match shown {
            Shown::CubeTilt => click(h, app, COMPASS_TILT),
            Shown::CubeSlice => click(h, app, COMPASS_SLICE),
            Shown::Plucker => click(h, app, COMPASS_PLUCKER),
            Shown::Jacobi => click(h, app, COMPASS_JACOBI),
            Shown::Shape => click(h, app, COMPASS_SHAPE),
        }
    }

    /// The readout `app` should show, each of its lines, as the contract's plane reads.
    fn readout(app: &App<MockSide>, shown: Shown) -> Vec<String> {
        let sim = &app.snapshot().sim;
        let view = View::read(sim);
        match shown {
            Shown::CubeTilt => compass::readout(&sim.plane.z0, &view, Touch::Tilt),
            Shown::CubeSlice => compass::readout(&sim.plane.z0, &view, Touch::Slice),
            Shown::Plucker => vec![views::readout(&views::plucker(&sim.plane))],
            Shown::Jacobi | Shown::Shape => vec!["strongest:".to_owned()],
        }
    }

    /// The readout of [`planes`] at each scale, in each view and mode, at the compass's minimums and where its cube is
    /// tallest, a taller cube narrowing the column: all of it whole in one view.
    #[test]
    fn the_minimums_hold_every_readout_at_every_scale() {
        let planes = planes();
        let tall = 2.0 * compass::MARGIN + MIN_COMPASS_W / 2.0;
        for scale in OFFERED {
            for shown in SHOWN {
                let (mut app, mut h) = rig(scale);
                show(&mut h, &mut app, shown);
                for (k, p) in planes.iter().enumerate() {
                    set_plane(&mut h, &mut app, p);
                    let text = readout(&app, shown);
                    for size in [
                        [MIN_COMPASS_W, MIN_BOTTOM_H],
                        [MIN_COMPASS_W, tall],
                        [MIN_COMPASS_W + 1.0, MIN_BOTTOM_H + 1.0],
                    ] {
                        let (output, panel) = panel_at(&mut h, &mut app, size);
                        let what = format!("{shown:?}, plane {k}, at {size:?}, scale {scale}");
                        check_whole(&output, panel, &text, &what);
                    }
                }
            }
        }
    }

    /// The requirement's own case: a tilted Plücker line, off every axis pair, at the compass's minimums. Its line is the
    /// long one: both names and a signed value. Control: the same line in the earlier compass loses the view.
    #[test]
    fn a_tilted_plucker_line_is_whole() {
        let (mut app, mut h) = rig(PIXELS_PER_POINT);
        show(&mut h, &mut app, Shown::Plucker);
        set_plane(&mut h, &mut app, &scattered(1));
        let text = readout(&app, Shown::Plucker);
        assert!(text[0].contains(" × "), "{text:?}");
        let (output, panel) = panel_at(&mut h, &mut app, [MIN_COMPASS_W, MIN_BOTTOM_H]);
        check_whole(&output, panel, &text, "at the minimums");
        let (mut app, mut h) = rig(PIXELS_PER_POINT);
        show(&mut h, &mut app, Shown::CubeTilt);
        set_plane(&mut h, &mut app, &plane_of(&tilted(90.0, 90.0, 0.0)));
        let text = readout(&app, Shown::CubeTilt);
        let (output, panel) = panel_at(&mut h, &mut app, [240.0, 160.0]);
        rejects("the widest readout in the compass replaced", || {
            check_whole(&output, panel, &text, "at the old minimums")
        });
    }

    /// The check that tilt mode's line where no plane is drawn, at the compass of `size` and `scale`, shows whole.
    fn no_plane_shows(scale: f32, size: [f32; 2]) -> impl FnOnce() {
        let (mut app, mut h) = rig(scale);
        show(&mut h, &mut app, Shown::CubeTilt);
        set_plane(&mut h, &mut app, &plane_of(&tilted(90.0, 90.0, 0.0)));
        let text = readout(&app, Shown::CubeTilt);
        assert!(text.last().expect("a line").starts_with("no plane"));
        let (output, panel) = panel_at(&mut h, &mut app, size);
        move || check_whole(&output, panel, &text, &format!("{size:?} at {scale}"))
    }

    /// `MIN_BOTTOM_H`'s doc: the widest readout's last row shows 336 wide from 155 up at 1 and 1.5 pixels per point, and
    /// from 157 at 2. A point under, it doesn't. (Measured 336 wide, the least width before the line named the map;
    /// the least width since, [`MIN_COMPASS_W`], only widens the column.)
    #[test]
    fn min_bottom_h_is_what_its_doc_measured() {
        for (scale, from) in [(1.0, 155.0), (1.5, 155.0), (2.0, 157.0)] {
            no_plane_shows(scale, [336.0, from])();
            rejects(
                &format!("a point under {from} at {scale}"),
                no_plane_shows(scale, [336.0, from - 1.0]),
            );
        }
        const { assert!(MIN_BOTTOM_H >= 157.0) };
    }

    /// `MIN_COMPASS_W`'s doc, the line citing "(Lean each axis)": at every scale offered the same line shows from
    /// 332 up at every height from `MIN_BOTTOM_H` to 197; at 330 wide and 177 high, at 2, it leaves the view, and at 326
    /// wide and 173 high, at 1.
    #[test]
    fn min_compass_w_is_what_its_doc_measured() {
        for scale in OFFERED {
            let mut high = MIN_BOTTOM_H;
            while high <= 197.0 {
                no_plane_shows(scale, [332.0, high])();
                high += 1.0;
            }
        }
        rejects(
            "330 wide and 177 high, at 2",
            no_plane_shows(2.0, [330.0, 177.0]),
        );
        rejects(
            "326 wide and 173 high, at 1",
            no_plane_shows(1.0, [326.0, 173.0]),
        );
        const { assert!(MIN_COMPASS_W >= 332.0) };
    }

    /// A flat plane at the sphere's pole: the longest thing a physical view says, the pole's line and the degenerate message
    /// together, under the grid at the compass's minimums.
    #[test]
    fn the_lines_under_the_grid_stay_in_the_panel() {
        for scale in OFFERED {
            let (mut app, mut h) = rig(scale);
            show(&mut h, &mut app, Shown::Shape);
            let mut flat = near_pole(0.0);
            flat.q2 = flat.q1;
            set_plane(&mut h, &mut app, &flat);
            let (output, panel) = panel_at(&mut h, &mut app, [MIN_COMPASS_W, MIN_BOTTOM_H]);
            let under = |panel: Rect| {
                for line in [physical::POLE_LINE, physical::DEGENERATE] {
                    let (laid, _) = text_in(&output, panel, line).expect("said under the grid");
                    assert!(panel.contains_rect(laid), "{line}: {laid:?} in {panel:?}");
                    assert!(
                        laid.max.x <= compass::square(panel).max.x,
                        "{line}: {laid:?} runs into the column"
                    );
                }
            };
            under(panel);
            // Control: the panel a little shorter, its foot where the message ends less a row.
            let (laid, _) = text_in(&output, panel, physical::DEGENERATE).expect("said");
            rejects("a panel the message passes", || {
                under(panel.with_max_y(laid.max.y - 4.0))
            });
        }
    }

    /// Asserts that no text in `rect` shows past it, nor, if `whole`, is cut by its clip.
    fn check_inside(output: &FullOutput, rect: Rect, whole: bool, what: &str) {
        let mut seen = 0;
        for c in &output.shapes {
            let Shape::Text(t) = &c.shape else { continue };
            if !rect.contains(t.pos) {
                continue;
            }
            seen += 1;
            let laid = t.galley.rect.translate(t.pos.to_vec2());
            let shows = laid.intersect(c.clip_rect);
            assert!(
                !shows.is_positive() || rect.expand(0.5).contains_rect(shows),
                "{what}: `{}` shows at {shows:?}, past {rect:?}",
                t.galley.text()
            );
            assert!(
                !whole || c.clip_rect.expand(0.5).contains_rect(laid),
                "{what}: `{}` at {laid:?} cut by {:?}",
                t.galley.text(),
                c.clip_rect
            );
        }
        assert!(seen > 0, "{what}: no text in {rect:?}");
    }

    /// [`check_inside`] for each panel of `l`; the compass's column and the Manifold view's rows scroll, so may be cut.
    fn check_panels(output: &FullOutput, l: &Layout, what: &str) {
        for (panel, rect, whole) in [
            ("Manifold view", l.manifold_view, false),
            ("Trajectory", l.trajectory, true),
            ("compass", l.compass, false),
            ("Time", l.time, true),
            ("Legend", l.legend, true),
        ] {
            check_inside(output, rect, whole, &format!("{what}: {panel}"));
        }
    }

    /// Window at its least: at the default splits every panel holds its text, in each of the compass's views.
    /// Control: Time under the width its own doc gives.
    #[test]
    fn at_the_least_window_every_panel_holds_its_text() {
        for scale in OFFERED {
            for shown in SHOWN {
                let (mut app, mut h) = rig(scale);
                show(&mut h, &mut app, shown);
                set_plane(&mut h, &mut app, &plane_of(&tilted(90.0, 90.0, 0.0)));
                h.set_size(LEAST_WINDOW.map(|points| (points * scale).round() as u32));
                for _ in 0..3 {
                    let _ = h.frame(&mut app, Vec::new());
                }
                let output = h.frame(&mut app, Vec::new());
                let l = Layout::new(h.screen(), scale);
                check_minimums(&l, "the least window");
                check_panels(&output, &l, &format!("{shown:?} at {scale}"));
            }
        }
        let (mut app, mut h) = rig(PIXELS_PER_POINT);
        let screen = h.screen();
        let l = Layout::new(screen, PIXELS_PER_POINT);
        app.splits.set(
            Splitter::TimeLegend,
            (l.time.min.x + MIN_TIME_W - 60.0) / screen.width(),
        );
        let _ = h.frame(&mut app, Vec::new());
        let output = h.frame(&mut app, Vec::new());
        let narrow = Layout::with_splits(screen, PIXELS_PER_POINT, &app.splits);
        rejects("Time under its minimum", || {
            check_inside(&output, narrow.time, true, "Time")
        });
    }

    fn press_at(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        }
    }

    /// `MIN_*` still hold a drag at the least window, `with_splits` untouched: each handle, both ways, to the
    /// window's edge, leaves every minimum met.
    #[test]
    fn at_the_least_window_a_drag_keeps_every_minimum() {
        for splitter in Splitter::ALL {
            let mut moved = false;
            for corner in [pos2(1.0, 1.0), pos2(1000.0, 1000.0)] {
                let (mut app, mut h) = rig(1.0);
                h.set_size(LEAST_WINDOW.map(|points| points as u32));
                let _ = h.frame(&mut app, Vec::new());
                let _ = h.frame(&mut app, Vec::new());
                let screen = h.screen();
                let before = Layout::with_splits(screen, 1.0, &app.splits);
                let from = before.handle(splitter).center();
                let to = pos2(
                    corner.x.min(screen.max.x - 1.0),
                    corner.y.min(screen.max.y - 1.0),
                );
                let _ = h.frame(&mut app, vec![Event::PointerMoved(from)]);
                let _ = h.frame(&mut app, vec![press_at(from, true)]);
                for k in 1..=6 {
                    let at = from + (to - from) * (k as f32 / 6.0);
                    let _ = h.frame(&mut app, vec![Event::PointerMoved(at)]);
                }
                let _ = h.frame(&mut app, vec![press_at(to, false)]);
                let _ = h.frame(&mut app, vec![Event::PointerGone]);
                let _ = h.frame(&mut app, Vec::new());
                let after = Layout::with_splits(screen, 1.0, &app.splits);
                check_minimums(&after, &format!("{splitter:?} dragged to {to:?}"));
                moved |= after.handle(splitter) != before.handle(splitter);
            }
            assert!(moved, "{splitter:?}: no drag moved it");
        }
        // Control: a split past what the drag allows, as a drag with no minimum would leave it.
        let screen = window(LEAST_WINDOW);
        let mut splits = Splits::default();
        splits.set(Splitter::CompassTime, 0.1);
        rejects("the compass dragged under its minimum", || {
            check_minimums(&Layout::with_splits(screen, 1.0, &splits), "dragged")
        });
    }
}
