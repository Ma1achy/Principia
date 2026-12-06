//! `console_open_close` (REQ-GUI-216; R-463 K4; render_gui_spec §G12): what the before-and-after benchmark's fix rests on,
//! on the mock and with no clock. The console opens whole in the frame its click lands: drawn, not faded and not left
//! to egui's invisible first pass; it lays out only the rows its log shows, however long the log, the whole of it still
//! scrolled to; the rows keep their columns and one line. And `gui --bench console-open-close`: its script, its numbers
//! and its command line. The times themselves are the human's Mac's (R-186). Each check also runs on an outcome it must
//! reject (R-176, through `rejects`; gui takes no dependency on validation, R-187).

use eframe::egui::{Color32, Event, Key, Modifiers, Rect, Shape};
use engine::contract::interface::EngineInterface;
use engine::contract::log::{Severity, Source};
use engine::contract::view_ui::Window;

use super::support::{focus, headless, mock_app, nodes_of, press, rejects};
use crate::app::{App, CONSOLE_ROWS};
use crate::bench::{
    self, Arms, FrameTime, Row, Table, CONTROL_FRAMES, FRAMES, LOG_SIZES, NAME, TAIL_MS, TARGET_MS,
};
use crate::capture::footer_point;
use crate::headless::Headless;
use crate::layout::Layout;
use crate::side::{EngineSide, MockSide};
use crate::windows::console::{self, COLUMNS, LOG, WINDOW};

/// A GUI on the mock whose console holds `lines` warnings, closed.
fn logged(lines: usize) -> (App<MockSide>, Headless) {
    let mut app = mock_app();
    let mut h = headless();
    for _ in 0..lines {
        app.side().engine().raise_warning();
    }
    for _ in 0..3 {
        let _ = h.frame(&mut app, Vec::new());
    }
    assert_eq!(app.console().len(), lines);
    (app, h)
}

/// A click on the footer's press and move; the release, the frame that opens it, is left to the caller.
fn to_release(h: &mut Headless, app: &mut App<MockSide>) -> Vec<Event> {
    let layout = Layout::new(h.screen(), h.pixels_per_point());
    let [moved, pressed, released] = crate::capture::click(footer_point(layout.footer));
    let _ = h.frame(app, moved);
    let _ = h.frame(app, pressed);
    released
}

/// The console's window's background's alpha among `shapes`: its frame, the rect the size of its place.
fn frame_alpha(shapes: &[eframe::egui::epaint::ClippedShape], at: Rect) -> Option<u8> {
    fn find(shape: &Shape, at: Rect) -> Option<Color32> {
        match shape {
            Shape::Vec(v) => v.iter().find_map(|s| find(s, at)),
            Shape::Rect(r) if (r.rect.min.y - at.min.y).abs() < 2.0 && r.rect.width() > 1000.0 => {
                Some(r.fill)
            }
            _ => None,
        }
    }
    shapes
        .iter()
        .find_map(|s| find(&s.shape, at))
        .map(|c| c.a())
}

#[test]
fn console_open_close_the_first_opening_draws_it_whole_in_the_clicks_frame() {
    let (mut app, mut h) = logged(5);
    let released = to_release(&mut h, &mut app);
    assert!(!app.is_open(Window::Console));
    let output = h.frame(&mut app, released);
    assert!(app.is_open(Window::Console), "opened by the click");
    assert_eq!(focus(&app), [WINDOW, console::HEADER]);
    // Drawn this frame: its rows are in the frame's output, not invisible.
    assert!(paints_a_row(&output), "no row in the opening frame");
    assert_eq!(output.platform_output.num_completed_passes, 2, "discarded");
    // At full strength: the frame's fill is what it is once settled.
    let rect = app.console_rect(&Layout::new(h.screen(), h.pixels_per_point()));
    let opening = frame_alpha(&output.shapes, rect).expect("its frame painted");
    for _ in 0..30 {
        let _ = h.frame(&mut app, Vec::new());
    }
    let settled = frame_alpha(&h.frame(&mut app, Vec::new()).shapes, rect).expect("its frame");
    assert_eq!(opening, settled, "faded in");
    rejects("an opening at half strength", || {
        assert_eq!(opening / 2, settled)
    });
}

/// Whether `output` paints a row of the mock's warning: painted, for an AccessKit tree holds a discarded pass's; and above
/// the footer, which shows the latest line itself. The capture's 900 points tall window's footer is at 876.
fn paints_a_row(output: &eframe::egui::FullOutput) -> bool {
    fn find(shape: &Shape) -> bool {
        match shape {
            Shape::Vec(v) => v.iter().any(find),
            Shape::Text(t) => {
                t.galley.job.text == crate::mock::MOCK_WARNING
                    && t.opacity_factor > 0.0
                    && t.pos.y < 870.0
            }
            _ => false,
        }
    }
    output.shapes.iter().any(|s| find(&s.shape))
}

/// Every text of `output`'s AccessKit tree.
fn nodes_of_all(output: &eframe::egui::FullOutput) -> Vec<String> {
    nodes_of(output).into_iter().map(|n| n.text).collect()
}

#[test]
fn console_open_close_a_later_opening_takes_one_pass_and_closing_is_at_once() {
    let (mut app, mut h) = logged(5);
    let released = to_release(&mut h, &mut app);
    let _ = h.frame(&mut app, released);
    for _ in 0..3 {
        let _ = h.frame(&mut app, Vec::new());
    }
    let centre = app
        .keyboard
        .place_of(console::CLOSE)
        .expect("×")
        .rect
        .center();
    let [moved, pressed, released] = crate::capture::click(centre);
    let _ = h.frame(&mut app, moved);
    let _ = h.frame(&mut app, pressed);
    let output = h.frame(&mut app, released);
    assert!(!app.is_open(Window::Console), "closed by the click");
    assert!(
        !paints_a_row(&output),
        "a closed console's rows painted in the closing frame"
    );
    let released = to_release(&mut h, &mut app);
    let output = h.frame(&mut app, released);
    assert!(app.is_open(Window::Console));
    assert_eq!(output.platform_output.num_completed_passes, 1, "no discard");
    assert!(paints_a_row(&output));
    // By the keys as well: Enter on the footer draws it in Enter's frame.
    press(&mut h, &mut app, Key::Escape, Modifiers::NONE);
    press(&mut h, &mut app, Key::Escape, Modifiers::NONE);
    assert!(!app.is_open(Window::Console));
    app.view.focus.path.clear();
    press(&mut h, &mut app, Key::Tab, Modifiers::SHIFT);
    let [enter, _] = crate::capture::key(Key::Enter, Modifiers::NONE);
    let output = h.frame(&mut app, enter);
    assert!(app.is_open(Window::Console), "Enter opens it");
    assert!(paints_a_row(&output));
    let closed = h.frame(&mut app, Vec::new());
    assert!(paints_a_row(&closed), "still open");
    press(&mut h, &mut app, Key::Escape, Modifiers::NONE);
    let gone = h.frame(&mut app, Vec::new());
    rejects("no row painted in the frame", || {
        assert!(paints_a_row(&gone))
    });
}

/// The rows the frame of `output` drew: the rows' severity labels, every row's first column.
fn rows_drawn(output: &eframe::egui::FullOutput) -> usize {
    nodes_of_all(output).iter().filter(|t| *t == "warn").count()
}

#[test]
fn console_open_close_only_the_rows_shown_are_laid_out_at_every_length() {
    let (mut app, mut h) = logged(CONSOLE_ROWS);
    let released = to_release(&mut h, &mut app);
    let _ = h.frame(&mut app, released);
    let _ = h.frame(&mut app, Vec::new());
    let output = h.frame(&mut app, Vec::new());
    let page = app.windows.console.page;
    assert!(page > 3, "{page}");
    let drawn = rows_drawn(&output);
    // The rows the rect shows, and the part-rows at its ends: egui's show_rows takes one each way.
    assert!(
        (page..=page + 3).contains(&drawn),
        "{drawn} rows, a page of {page}"
    );
    rejects("every row laid out", || {
        assert!((page..=page + 3).contains(&CONSOLE_ROWS))
    });
    // The whole log is still there: the keys go to its last entry, and it is drawn there.
    press(&mut h, &mut app, Key::ArrowDown, Modifiers::NONE);
    press(&mut h, &mut app, Key::Enter, Modifiers::NONE);
    assert_eq!(focus(&app), [WINDOW, LOG]);
    press(&mut h, &mut app, Key::End, Modifiers::NONE);
    let _ = h.frame(&mut app, Vec::new());
    let output = h.frame(&mut app, Vec::new());
    let top = app.windows.console.top_row;
    assert_eq!(top, CONSOLE_ROWS - page, "at the last entry");
    let drawn = rows_drawn(&output);
    assert!(
        (page..=page + 3).contains(&drawn),
        "{drawn} rows at the end"
    );
}

#[test]
fn console_open_close_rows_keep_their_columns_and_one_line() {
    let mut app = mock_app();
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    app.side().engine().raise_error();
    app.side().engine().raise_warning();
    // A line past the log's edge, and one of two lines: each still one row.
    app.log_warning(format!("{}\nsecond line", "a long message ".repeat(60)));
    let _ = h.frame(&mut app, Vec::new());
    let at = app.console()[0].at;
    assert!(console::time_of_day(at).len() == COLUMNS[1]);
    assert_eq!(COLUMNS[0], Severity::Error.name().len());
    assert_eq!(COLUMNS[2], Source::Integrator.name().len());
    for s in [Severity::Warn, Severity::Info] {
        assert!(s.name().len() <= COLUMNS[0]);
    }
    for s in [
        Source::Stain,
        Source::Quadtree,
        Source::Contract,
        Source::App,
    ] {
        assert!(s.name().len() <= COLUMNS[2]);
    }
    let output = h.frame(&mut app, Vec::new());
    let nodes = nodes_of(&output);
    let x = |text: &str| -> Vec<f32> {
        nodes
            .iter()
            .filter(|n| n.text == text)
            .map(|n| n.rect.min.x)
            .collect()
    };
    // Each row's source's column starts at one x, however long its severity's name.
    let (a, b) = (x(Source::Integrator.name()), x(Source::Stain.name()));
    assert_eq!((a.len(), b.len()), (1, 1), "the two rows");
    assert_eq!(a[0], b[0], "the columns line up");
    rejects("columns that do not line up", || {
        assert_eq!(a[0] + 1.0, b[0])
    });
    // A row is `line` tall and the next `row_h` on, as the keys' scroll takes it.
    let y = |text: &str| {
        nodes
            .iter()
            .find(|n| n.text == text)
            .expect("a row")
            .rect
            .center()
            .y
    };
    for (a, b) in [
        (Source::App, Source::Integrator),
        (Source::Integrator, Source::Stain),
    ] {
        let gap = (y(a.name()) - y(b.name())).abs();
        assert!((gap - 21.0).abs() < 1.0, "rows {gap} apart");
    }
}

fn time(layout_ms: f64) -> FrameTime {
    FrameTime {
        layout_ms,
        ..FrameTime::default()
    }
}

#[test]
fn console_open_close_bench_a_frame_totals_its_parts() {
    let frame = FrameTime {
        layout_ms: 1.0,
        filter_ms: 2.0,
        rows_ms: 4.0,
        tessellate_ms: 8.0,
        submit_ms: 16.0,
        wait_ms: 32.0,
        passes: 1,
    };
    assert_eq!(frame.total_ms(), 63.0);
    assert_eq!(frame.cpu_ms(), 31.0, "all but the wait");
    rejects("a CPU part with the wait in it", || {
        assert_eq!(frame.cpu_ms(), frame.total_ms())
    });
    rejects("a total short of a part", || {
        assert_eq!(frame.total_ms(), 15.0)
    });
}

#[test]
fn console_open_close_bench_a_row_reads_its_cycles() {
    let row = Row {
        frame: "f",
        times: [5.0, 1.0, 9.0, 2.0, 3.0].map(time).to_vec(),
    };
    assert_eq!(row.first_ms(), 5.0);
    assert_eq!(row.median_ms(), 3.0);
    assert_eq!(row.slowest().total_ms(), 9.0);
    let even = Row {
        frame: "f",
        times: [1.0, 2.0].map(time).to_vec(),
    };
    assert_eq!(even.median_ms(), 2.0, "the upper of two");
    let none = Row {
        frame: "f",
        times: Vec::new(),
    };
    assert_eq!(none.first_ms(), 0.0);
    assert_eq!(none.median_ms(), 0.0);
    assert_eq!(none.slowest(), FrameTime::default());
    rejects("a median that is the first cycle's", || {
        assert_eq!(row.median_ms(), row.first_ms())
    });
}

/// A table of one frame at each of `ms`.
fn table(ms: &[(&'static str, f64)]) -> Table {
    Table {
        log: 7,
        rows: ms
            .iter()
            .map(|(frame, ms)| Row {
                frame,
                times: vec![time(*ms)],
            })
            .collect(),
    }
}

#[test]
fn console_open_close_bench_the_target_is_every_frame_under_one_at_60_fps() {
    assert!((TARGET_MS - 16.667).abs() < 1e-3);
    assert_eq!(
        table(&[("a", 2.0), ("b", 9.0), ("c", 3.0)]).worst(),
        ("b", 9.0)
    );
    assert!(table(&[("a", TARGET_MS - 0.01)]).meets_target());
    assert!(!table(&[("a", TARGET_MS)]).meets_target(), "at the target");
    assert!(!table(&[("a", 1.0), ("b", TARGET_MS + 0.01)]).meets_target());
    rejects("a frame over the target passed", || {
        assert!(table(&[("a", 100.0)]).meets_target())
    });
    let met = bench::render_table(&table(&[("a", 2.0)]));
    assert!(met.contains("log 7 entries"), "{met}");
    assert!(
        met.contains("target 16.7 ms on the CPU part (R-667): met, the largest 2.00 ms at `a`"),
        "{met}"
    );
    let missed = bench::render_table(&table(&[("b", 20.0)]));
    assert!(
        missed.contains("MISSED, the largest 20.00 ms at `b`"),
        "{missed}"
    );
}

#[test]
fn console_open_close_bench_measures_each_size_each_frame_each_cycle() {
    assert_eq!(LOG_SIZES, [0, 1_000, CONSOLE_ROWS], "R-463 K4's three");
    let tables = bench::measure(&[0, 7], 2, None);
    assert_eq!(tables.iter().map(|t| t.log).collect::<Vec<_>>(), [0, 7]);
    for t in &tables {
        let frames: Vec<&str> = t.rows.iter().map(|r| r.frame).collect();
        assert_eq!(frames, FRAMES);
        for row in &t.rows {
            assert_eq!(row.times.len(), 2, "{}", row.frame);
            assert!(row.times.iter().all(|f| f.layout_ms > 0.0), "{}", row.frame);
        }
        // The console's rows are timed only while it is open: not before it opens, nor after it closes.
        let rows = |frame: &str| {
            let row = t.rows.iter().find(|r| r.frame == frame).expect("the frame");
            row.times.iter().map(|f| f.rows_ms).sum::<f64>()
        };
        assert_eq!(rows("closed, before"), 0.0);
        assert!(rows("open: click") > 0.0, "drawn in the click's frame");
        assert!(rows("open, before") > 0.0);
        assert_eq!(rows("close: +1"), 0.0, "closed by the click's frame");
        assert_eq!(rows("close: +2"), 0.0);
        rejects("a console closed all along", || {
            assert_eq!(rows("open: +1"), 0.0)
        });
    }
}

#[test]
fn console_open_close_bench_takes_only_its_name() {
    let no_canvas = || -> Result<_, String> { panic!("no benchmark should have opened a device") };
    let err = bench::run(Some("bogus"), no_canvas).expect_err("an unknown benchmark ran");
    assert!(
        err.contains("no benchmark `bogus`") && err.contains(NAME),
        "{err}"
    );
    let err = bench::run(None, no_canvas).expect_err("no name ran");
    assert!(err.contains("--bench needs a name"), "{err}");
    // The device's failure is the command's; it never measures without one.
    let failed = bench::run(Some(NAME), || Err("no adapter".to_owned()));
    assert_eq!(failed, Err("no adapter".to_owned()));
    rejects("a benchmark that ran on no name", || {
        bench::run(None, no_canvas).unwrap();
    });
    let args = ["--bench".to_owned(), "bogus".to_owned()];
    let err = crate::cli::mock::dispatch(&args, |_, _, _| Ok(())).expect_err("through the command");
    assert!(err.contains("no benchmark `bogus`"), "{err}");
    let args = ["nope".to_owned()];
    let err = crate::cli::mock::dispatch(&args, |_, _, _| Ok(())).expect_err("unknown");
    assert!(err.contains(&format!("--bench {NAME}")), "{err}");
}

#[test]
fn console_open_close_bench_draws_each_frame_through_wgpu() {
    let canvas = crate::cli::mock::canvas_flagging(None).expect("the mock's device");
    let tables = bench::measure(&[3], 1, Some(canvas));
    assert_eq!(tables[0].log, 3);
    let wgpu = |t: &Table| -> f64 {
        let times = t.rows.iter().flat_map(|r| r.times.iter());
        times.map(|f| f.submit_ms + f.wait_ms).sum()
    };
    assert!(wgpu(&tables[0]) > 0.0, "nothing drawn");
    for row in &tables[0].rows {
        let frame = row.times[0];
        assert!(frame.submit_ms > 0.0, "{}", row.frame);
        assert!(frame.wait_ms > 0.0, "{}", row.frame);
        assert!(frame.tessellate_ms > 0.0, "{}", row.frame);
    }
    let none = bench::measure(&[0], 1, None);
    rejects("a run with no device drew", || {
        assert!(wgpu(&none[0]) > 0.0)
    });
}

#[test]
fn console_open_close_bench_the_report_names_its_run_and_every_size() {
    let report = bench::report(&[
        Arms {
            action: table(&[("a", 2.0)]),
            control: table(&[("c", 4.0)]),
        },
        Arms {
            action: table(&[("b", 3.0)]),
            control: table(&[("d", 5.0)]),
        },
    ]);
    assert!(
        report.contains("control, no console action: log 7 entries"),
        "{report}"
    );
    assert!(report.contains("`c`") && report.contains("`d`"), "{report}");
    assert!(
        report.find("`a`") < report.find("`c`") && report.find("`c`") < report.find("`b`"),
        "each size's control beside it: {report}"
    );
    assert!(
        report.starts_with(&format!("{NAME}: 2160 x 1350 px at 1.5 pixels per point, ")),
        "{report}"
    );
    assert!(report.contains("`a`") && report.contains("`b`"), "{report}");
    assert_eq!(
        report.contains("A DEBUG BUILD"),
        cfg!(debug_assertions),
        "{report}"
    );
    rejects("a report of nothing", || {
        assert!(bench::report(&[]).contains("`a`"))
    });
}

#[test]
fn console_open_close_bench_its_numbers_convert() {
    assert_eq!(bench::ms(0.5), 500.0);
    assert_eq!(bench::ms(2.0), 2000.0);
    assert_eq!(bench::submit_and_wait(2.0, 8.0, 3.0), (5000.0, 8000.0));
    rejects("the time after the wait taken off", || {
        assert_eq!(bench::submit_and_wait(2.0, 8.0, 3.0).0, -1000.0)
    });
    assert_eq!(bench::rest_of(10.0, 2.0, 3.0), 5.0);
    assert_eq!(bench::rest_of(1.0, 2.0, 3.0), 0.0, "never below zero");
    rejects("a rest with the rows added", || {
        assert_eq!(bench::rest_of(10.0, 2.0, 3.0), 11.0)
    });
    // The first of two equally slow frames is the one named.
    assert_eq!(table(&[("a", 5.0), ("b", 5.0)]).worst(), ("a", 5.0));
}

#[test]
fn console_open_close_bench_starts_with_the_log_asked_for_settled() {
    for log in [0, 1, 7] {
        let run = bench::Run::new(log, None);
        assert_eq!(run.app.console().len(), log, "the log it measures at");
        assert!(run.headless.ctx.cumulative_pass_nr() > 10, "settled");
    }
    let run = bench::Run::new(1, None);
    let got = run.app.console().len();
    rejects("a log not filled", || assert_eq!(got, 7));
}

#[test]
fn console_open_close_bench_each_logged_line_is_its_own_millisecond() {
    let run = bench::Run::new(3, None);
    let lines: Vec<&str> = run.app.console().iter().map(|e| &*e.message).collect();
    let ends = |wanted: [&str; 3]| {
        assert_eq!(lines.len(), wanted.len(), "{lines:?}");
        for (line, t) in lines.iter().zip(wanted) {
            assert!(line.ends_with(&format!(" → {t}")), "{line} ends at {t}");
        }
    };
    ends(["0", "0.001", "0.002"]);
    rejects("a second's step between lines", || ends(["0", "1", "2"]));
    rejects("every line the same", || ends(["0", "0", "0"]));
}

#[test]
fn console_open_close_bench_times_the_filter_while_open() {
    let tables = bench::measure(&[1000], 2, None);
    let filter: f64 = tables[0]
        .rows
        .iter()
        .filter(|r| r.frame == "open, before")
        .flat_map(|r| r.times.iter().map(|f| f.filter_ms))
        .sum();
    assert!(filter > 0.0, "{filter}");
    rejects("no filter timed", || assert!(filter <= 0.0));
}

/// A GUI on the mock with a figure, the keys on, settled.
fn with_figure() -> (App<MockSide>, Headless) {
    let canvas = crate::cli::mock::canvas_flagging(None).expect("the mock's device");
    let side = MockSide::new(crate::mock::MockEngine::new(), Some(canvas));
    let mut app = App::new(side, crate::capture::FORMAT);
    let mut h = headless();
    for _ in 0..3 {
        let _ = h.frame(&mut app, Vec::new());
    }
    (app, h)
}

/// The figure's clip in `output`: its paint callback's.
fn figure_clip(output: &eframe::egui::FullOutput) -> Rect {
    output
        .shapes
        .iter()
        .find(|s| matches!(s.shape, Shape::Callback(_)))
        .expect("the figure painted")
        .clip_rect
}

/// The frame of `key`'s press: the keys act and the figure paints in it.
fn key_frame(h: &mut Headless, app: &mut App<MockSide>, key: Key) -> Rect {
    let [down, up] = crate::capture::key(key, Modifiers::NONE);
    let clip = figure_clip(&h.frame(app, down));
    let _ = h.frame(app, up);
    clip
}

#[test]
fn console_open_close_the_figures_clip_follows_the_console_in_the_same_frame() {
    let (mut app, mut h) = with_figure();
    let layout = Layout::new(h.screen(), h.pixels_per_point());
    let whole = layout.figure;
    let covered = |clip: Rect| assert!(clip.height() <= 0.0, "the figure over it: {clip:?}");
    let shown = |clip: Rect| assert_eq!(clip, whole);
    press(&mut h, &mut app, Key::Tab, Modifiers::SHIFT);
    // Docked over the bottom row it covers none of the figure.
    shown(key_frame(&mut h, &mut app, Key::Enter));
    assert!(app.is_open(Window::Console));
    // M's frame: covered at once, and restored at once.
    let maximised = key_frame(&mut h, &mut app, Key::M);
    covered(maximised);
    shown(key_frame(&mut h, &mut app, Key::M));
    covered(key_frame(&mut h, &mut app, Key::M));
    // Esc's frame, closed while maximised: all of it back at once.
    let closing = key_frame(&mut h, &mut app, Key::Escape);
    assert!(!app.is_open(Window::Console));
    shown(closing);
    // Opened again, still maximised: covered in its opening frame.
    let opening = key_frame(&mut h, &mut app, Key::Enter);
    assert!(app.is_open(Window::Console));
    assert!(app.windows.console.maximised);
    covered(opening);
    // By a click on the footer, which lands after the page is drawn.
    let _ = key_frame(&mut h, &mut app, Key::Escape);
    let released = to_release(&mut h, &mut app);
    covered(figure_clip(&h.frame(&mut app, released)));
    // A console part way up the figure: the figure stops at its top edge.
    let _ = key_frame(&mut h, &mut app, Key::M);
    let top = whole.center().y;
    app.splits.set_console_top(Some(top / h.screen().height()));
    let clip = figure_clip(&h.frame(&mut app, Vec::new()));
    assert!((clip.max.y - top).abs() < 1.0, "{clip:?} at {top}");
    assert_eq!(clip.min, whole.min);
    // The controls: the clip the frame before each change had.
    rejects("the frame before M's clip", || covered(whole));
    rejects("the frame before Esc's clip", || shown(maximised));
    rejects("a clip that ignored the edge", || {
        assert!((whole.max.y - top).abs() < 1.0)
    });
}

#[test]
fn console_open_close_a_discarded_pass_is_no_clock_tick() {
    let (mut app, mut h) = logged(1);
    app.view.transport.playing = true;
    let t = |h: &mut Headless, app: &mut App<MockSide>| {
        let _ = h.frame(app, Vec::new());
        app.snapshot().render.playhead.t
    };
    let t0 = t(&mut h, &mut app);
    let t1 = t(&mut h, &mut app);
    let tick = t1 - t0;
    assert!(tick > 0.0, "it plays");
    // The console's first opening: a frame of two passes (only key frames keep the pointer's frames out of the count).
    app.view.focus.path.clear();
    press(&mut h, &mut app, Key::Tab, Modifiers::SHIFT);
    let before = t(&mut h, &mut app);
    let [down, _] = crate::capture::key(Key::Enter, Modifiers::NONE);
    let output = h.frame(&mut app, down);
    assert_eq!(output.platform_output.num_completed_passes, 2);
    let after = t(&mut h, &mut app);
    let check = |moved: f64| assert!((moved - 2.0 * tick).abs() < 1e-9, "{moved}, a tick {tick}");
    check(after - before);
    rejects("three ticks in two frames", || check(3.0 * tick));
}

#[test]
fn console_open_close_outside_the_bench_the_drawing_reads_no_clock() {
    let (mut app, mut h) = logged(3);
    let released = to_release(&mut h, &mut app);
    let _ = h.frame(&mut app, released);
    let _ = h.frame(&mut app, Vec::new());
    assert!(app.is_open(Window::Console));
    let timing = app.windows.console.timing;
    assert_eq!(timing, None);
    // Asked, it times; it never starts by itself.
    app.windows.console.timing = Some(console::Timing::default());
    let _ = h.frame(&mut app, Vec::new());
    let timed = app.windows.console.timing;
    assert!(timed.is_some_and(|t| t.rows_s > 0.0), "{timed:?}");
    rejects("a timing kept with no bench", || assert_eq!(timed, None));
}

/// Asserts the figure's `clip` is what the console `drawn` leaves of `whole`.
fn clip_matches(clip: Rect, drawn: Rect, whole: Rect) {
    let bottom = whole.max.y.min(drawn.min.y);
    assert!(
        (clip.max.y - bottom).abs() < 0.5 && clip.min == whole.min,
        "the figure {clip:?} under a console {drawn:?}"
    );
}

/// The frames of `events`, each one's clip checked against the console that frame drew; the last frame's clip and console.
fn frames_match(
    h: &mut Headless,
    app: &mut App<MockSide>,
    events: Vec<Vec<Event>>,
    whole: Rect,
) -> (Rect, Rect) {
    let mut last = None;
    for events in events {
        let clip = figure_clip(&h.frame(app, events));
        let drawn = app.keyboard.place_of(WINDOW).expect("the console").rect;
        clip_matches(clip, drawn, whole);
        last = Some((clip, drawn));
    }
    last.expect("a frame")
}

#[test]
fn console_open_close_a_toggle_by_the_pointer_clips_the_figure_as_it_draws_the_console() {
    let (mut app, mut h) = with_figure();
    let layout = Layout::new(h.screen(), h.pixels_per_point());
    let whole = layout.figure;
    press(&mut h, &mut app, Key::Tab, Modifiers::SHIFT);
    press(&mut h, &mut app, Key::Enter, Modifiers::NONE);
    for _ in 0..3 {
        let _ = h.frame(&mut app, Vec::new());
    }
    let button = |app: &App<MockSide>| {
        let place = app.keyboard.place_of(console::MAXIMISE).expect("maximise");
        place.rect.center()
    };
    // The click that maximises: covered, in the frame the console fills the height.
    let click = crate::capture::click(button(&app)).to_vec();
    let (covering, drawn) = frames_match(&mut h, &mut app, click, whole);
    assert!(app.windows.console.maximised);
    assert_eq!(drawn.min.y.round(), layout.page.min.y.round());
    assert!(covering.height() <= 0.0, "{covering:?}");
    // The click that restores: the figure back, in the frame the console drops.
    let click = crate::capture::click(button(&app)).to_vec();
    let (restored, docked) = frames_match(&mut h, &mut app, click, whole);
    assert!(!app.windows.console.maximised);
    assert_eq!(restored, whole);
    // Maximised again, by the keys, then the edge's double-click: back at the default in its frame.
    let _ = key_frame(&mut h, &mut app, Key::M);
    let edge = eframe::egui::pos2(200.0, layout.page.min.y);
    let double: Vec<Vec<Event>> = crate::capture::click(edge)
        .into_iter()
        .chain(crate::capture::click(edge))
        .collect();
    h.set_frame_step(0.05);
    let (after, reset) = frames_match(&mut h, &mut app, double, whole);
    h.set_frame_step(crate::headless::FRAME_S);
    assert!(!app.windows.console.maximised, "reset");
    assert_eq!(after, whole);
    assert_eq!(reset.min.y.round(), docked.min.y.round());
    // A drag from maximised is read before anything is drawn: every frame of it matches.
    let _ = key_frame(&mut h, &mut app, Key::M);
    let to = edge + eframe::egui::vec2(0.0, 300.0);
    let press_at = |pos, pressed| Event::PointerButton {
        pos,
        button: eframe::egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let drag = vec![
        vec![Event::PointerMoved(edge)],
        vec![press_at(edge, true)],
        vec![Event::PointerMoved(to)],
        vec![press_at(to, false)],
        Vec::new(),
    ];
    let (part, _) = frames_match(&mut h, &mut app, drag, whole);
    assert!((part.max.y - to.y).abs() < 1.0, "{part:?}");
    // The controls: each frame's clip against the console of the state before it.
    rejects("the figure over the restored console's old place", || {
        clip_matches(restored, drawn, whole)
    });
    rejects("the figure blanked over a docked console", || {
        clip_matches(covering, docked, whole)
    });
}

#[test]
fn console_open_close_no_hover_in_the_frame_it_opens_over_the_pointer() {
    let (mut app, mut h) = logged(1);
    let layout = Layout::new(h.screen(), h.pixels_per_point());
    press(&mut h, &mut app, Key::Tab, Modifiers::SHIFT);
    press(&mut h, &mut app, Key::Enter, Modifiers::NONE);
    press(&mut h, &mut app, Key::M, Modifiers::NONE);
    press(&mut h, &mut app, Key::Escape, Modifiers::NONE);
    assert!(!app.is_open(Window::Console));
    assert!(app.windows.console.maximised, "it reopens maximised");
    // The pointer on the figure hovers it.
    let over = layout.figure.center();
    let _ = h.frame(&mut app, vec![Event::PointerMoved(over)]);
    let _ = h.frame(&mut app, Vec::new());
    let hover = |app: &mut App<MockSide>| app.side().engine().snapshot().render.hover;
    let before = hover(&mut app);
    let none = |got: &engine::contract::render_state::Hover| assert_eq!(*got, Default::default());
    rejects("a hover on the bare figure", || none(&before));
    // Enter, the pointer unmoved: the opening frame already sends none.
    let [enter, _] = crate::capture::key(Key::Enter, Modifiers::NONE);
    let output = h.frame(&mut app, enter);
    assert!(app.is_open(Window::Console));
    assert_eq!(output.platform_output.num_completed_passes, 1);
    none(&hover(&mut app));
}

#[test]
fn console_open_close_bench_the_columns_split_the_cpu_from_the_wait() {
    let slow = FrameTime {
        submit_ms: 1.25,
        wait_ms: 20.5,
        passes: 1,
        ..FrameTime::default()
    };
    let t = Table {
        log: 7,
        rows: vec![Row {
            frame: "a",
            times: vec![slow],
        }],
    };
    let text = bench::render_table(&t);
    assert!(text.contains("submit") && text.contains("wait"), "{text}");
    assert!(!text.contains("wgpu"), "{text}");
    let row = text.lines().nth(2).expect("the row");
    let cells: Vec<&str> = row.split_whitespace().collect();
    assert_eq!(&cells[cells.len() - 3..], ["1.25", "20.50", "1"], "{text}");
    assert!(
        text.contains(
            "of 1 frames: 1 at or over 16.7 ms, 1 at or over 10.0 ms; the largest CPU part 1.25 ms"
        ),
        "{text}"
    );
    // Judged on the CPU part, the wait reported (R-667).
    assert!(text.contains("met, the largest 1.25 ms at `a`"), "{text}");
    assert!(
        text.contains(
            "reported, not judged: the slowest whole frame 21.75 ms at `a`, its wait on the device 20.50 ms"
        ),
        "{text}"
    );
    rejects("a wait read as the CPU's", || {
        assert_eq!(&cells[cells.len() - 3..], ["20.50", "1.25", "1"])
    });
    rejects("a frame slow on the wait judged", || {
        assert!(text.contains("MISSED"))
    });
}

#[test]
fn console_open_close_bench_a_table_counts_every_frame_at_a_limit() {
    let t = Table {
        log: 0,
        rows: vec![
            Row {
                frame: "a",
                times: [TAIL_MS - 0.01, TAIL_MS, 30.0].map(time).to_vec(),
            },
            Row {
                frame: "b",
                times: [TAIL_MS + 0.01, TARGET_MS].map(time).to_vec(),
            },
        ],
    };
    assert_eq!(t.at_or_over(TAIL_MS), 4, "at the limit counts");
    assert_eq!(t.at_or_over(TARGET_MS), 2, "at the target counts");
    assert_eq!(t.at_or_over(31.0), 0);
    rejects("only each row's slowest counted", || {
        assert_eq!(t.at_or_over(TAIL_MS), 2)
    });
    // The largest CPU part is over every frame, not only the slowest, and leaves out the wait.
    let waited = FrameTime {
        wait_ms: 50.0,
        layout_ms: 1.0,
        ..FrameTime::default()
    };
    let t = Table {
        log: 0,
        rows: vec![Row {
            frame: "a",
            times: vec![waited, time(4.0)],
        }],
    };
    assert_eq!(t.largest_cpu_ms(), 4.0);
    assert_eq!(t.worst().1, 51.0, "the slowest whole frame, reported");
    assert!(t.meets_target(), "a frame slow on the wait meets (R-667)");
    rejects("a judgement of the whole frame", || {
        assert!(!t.meets_target())
    });
}

/// A frame of `cpu_ms` spent through wgpu and `wait_ms` on the device.
fn waited(cpu_ms: f64, wait_ms: f64) -> FrameTime {
    FrameTime {
        submit_ms: cpu_ms,
        wait_ms,
        ..FrameTime::default()
    }
}

#[test]
fn console_open_close_bench_the_cpu_part_is_judged_and_the_wait_reported() {
    let one = |frame: FrameTime| Table {
        log: 0,
        rows: vec![Row {
            frame: "a",
            times: vec![frame],
        }],
    };
    // At the boundary, on the CPU part alone, however long the wait.
    assert!(one(waited(TARGET_MS - 0.01, 100.0)).meets_target());
    assert!(!one(waited(TARGET_MS, 0.0)).meets_target(), "at the target");
    assert!(!one(waited(TARGET_MS + 0.01, 0.0)).meets_target());
    let split = FrameTime {
        layout_ms: 10.0,
        submit_ms: TARGET_MS - 10.0,
        ..FrameTime::default()
    };
    assert!(!one(split).meets_target(), "the CPU's parts summed");
    rejects("the wait judged", || {
        assert!(!one(waited(1.0, 100.0)).meets_target())
    });
    // The largest CPU part over every frame, which need not be the slowest whole frame, the first of equals named.
    let t = Table {
        log: 0,
        rows: vec![
            Row {
                frame: "a",
                times: vec![waited(1.0, 50.0), waited(2.0, 0.0)],
            },
            Row {
                frame: "b",
                times: vec![waited(3.0, 0.0), waited(4.0, 0.0)],
            },
            Row {
                frame: "c",
                times: vec![waited(4.0, 0.0), waited(1.0, 50.0)],
            },
        ],
    };
    assert_eq!(t.worst_cpu(), ("b", 4.0));
    assert_eq!(t.slowest_whole(), ("a", waited(1.0, 50.0)));
    assert_eq!(t.worst(), ("a", 51.0));
    rejects("the slowest whole frame judged", || {
        assert_eq!(t.worst_cpu().0, t.slowest_whole().0)
    });
    let empty = Table {
        log: 0,
        rows: Vec::new(),
    };
    assert_eq!(empty.worst_cpu(), ("", 0.0));
    assert_eq!(empty.slowest_whole(), ("", FrameTime::default()));
    let text = bench::render_table(&t);
    assert!(
        text.contains("target 16.7 ms on the CPU part (R-667): met, the largest 4.00 ms at `b`"),
        "{text}"
    );
    assert!(
        text.contains("the slowest whole frame 51.00 ms at `a`, its wait on the device 50.00 ms"),
        "{text}"
    );
}

#[test]
fn console_open_close_bench_fishers_p_is_the_upper_tail() {
    let close = |a: f64, b: f64| (a - b).abs() < 1e-9;
    assert!(close(bench::fisher_greater(1, 1, 0, 1), 0.5));
    assert!(close(bench::fisher_greater(2, 2, 0, 2), 1.0 / 6.0));
    assert!(
        close(bench::fisher_greater(0, 5, 3, 5), 1.0),
        "none: certain"
    );
    assert!(close(bench::fisher_greater(1, 1, 1, 1), 1.0), "every frame");
    assert!(close(bench::fisher_greater(2, 5, 2, 3), 13.0 / 14.0));
    // Job 702's counts (RQ-671): about 0.31 and 0.10.
    assert!(close(
        bench::fisher_greater(3, 3600, 1, 3600),
        0.312_447_898_575_14
    ));
    assert!(close(
        bench::fisher_greater(31, 3600, 21, 3600),
        0.104_976_188_036_797
    ));
    rejects("the lower tail", || {
        assert!(close(bench::fisher_greater(2, 2, 0, 2), 1.0))
    });
}

#[test]
fn console_open_close_bench_the_report_compares_the_arms_beside_the_verdict() {
    let arms = [
        Arms {
            action: table(&[("a", 20.0), ("b", 12.0)]),
            control: table(&[("c", 30.0)]),
        },
        Arms {
            action: table(&[("a", 20.0), ("b", 12.0), ("x", 1.0)]),
            control: table(&[("c", 2.0), ("d", 17.0)]),
        },
    ];
    let at_target = bench::Tail::of(&arms, TARGET_MS);
    assert_eq!(at_target.limit_ms, TARGET_MS);
    assert_eq!((at_target.action, at_target.control), ((2, 5), (2, 3)));
    let in_tail = bench::Tail::of(&arms, TAIL_MS);
    assert_eq!((in_tail.action, in_tail.control), ((4, 5), (2, 3)));
    assert!((at_target.p() - 13.0 / 14.0).abs() < 1e-9);
    assert!((in_tail.p() - 9.0 / 14.0).abs() < 1e-9);
    rejects("the arms swapped", || {
        assert_eq!(at_target.p(), bench::fisher_greater(2, 3, 2, 5))
    });
    let report = bench::report(&arms);
    let lines = [
        "action against control, every size (R-667: reported, not a gate)",
        "at or over 16.7 ms: action 2 of 5, control 2 of 3, one-sided Fisher p 0.929",
        "at or over 10.0 ms: action 4 of 5, control 2 of 3, one-sided Fisher p 0.643",
    ];
    for line in lines {
        assert!(report.contains(line), "{line} in {report}");
    }
    assert!(
        report.find(lines[0]) > report.rfind("control, no console action"),
        "after every table: {report}"
    );
    rejects("a comparison of the first size only", || {
        assert!(report.contains("action 1 of 2"))
    });
}

#[test]
fn console_open_close_bench_the_control_measures_the_same_frames_with_no_console() {
    let arms = bench::measure_arms(&[0, 7], 2, None);
    assert_eq!(arms.len(), 2);
    for (arm, log) in arms.iter().zip([0, 7]) {
        assert_eq!((arm.action.log, arm.control.log), (log, log));
        let names = |t: &Table| t.rows.iter().map(|r| r.frame).collect::<Vec<_>>();
        assert_eq!(names(&arm.action), FRAMES);
        assert_eq!(names(&arm.control), CONTROL_FRAMES);
        for row in &arm.control.rows {
            assert_eq!(row.times.len(), 2, "{}", row.frame);
            for frame in &row.times {
                assert!(frame.layout_ms > 0.0, "{}", row.frame);
                assert_eq!(frame.filter_ms, 0.0, "{}: filtered", row.frame);
                assert_eq!(frame.rows_ms, 0.0, "{}: the console drawn", row.frame);
            }
        }
        let open = arm.action.rows.iter().find(|r| r.frame == "open, before");
        let rows_ms = open.expect("the frame").times[0].rows_ms;
        rejects("a control arm with the console open", || {
            assert_eq!(rows_ms, 0.0)
        });
    }
}

#[test]
fn console_open_close_bench_a_control_cycle_takes_as_many_frames_as_a_cycle() {
    let mut run = bench::Run::new(0, None);
    let time = |run: &bench::Run| run.headless.ctx.input(|i| i.time);
    // The first cycle's opening may ask for a second pass; input time counts frames, one step each.
    let start = time(&run);
    let _ = run.cycle();
    let cycle = time(&run) - start;
    let start = time(&run);
    let _ = run.control_cycle();
    let control = time(&run) - start;
    assert!(cycle > 0.0);
    assert!((cycle - control).abs() < 1e-6, "{cycle} and {control}");
    rejects("a control a frame short", || {
        assert!((cycle - (control - 1.0 / 60.0)).abs() < 1e-6)
    });
    // It leaves the console closed for the next cycle, whose click must open it.
    let shown = run.cycle()[1].rows_ms;
    assert!(shown > 0.0, "the next cycle's opening drew nothing");
}

#[test]
fn console_open_close_bench_the_control_tail_limit_is_not_the_target() {
    assert_eq!(TAIL_MS, 10.0);
    let text = bench::render_table(&table(&[("a", 12.0)]));
    assert!(
        text.contains("target 16.7 ms on the CPU part (R-667): met"),
        "{text}"
    );
    assert!(
        text.contains("0 at or over 16.7 ms, 1 at or over 10.0 ms"),
        "{text}"
    );
    rejects("a frame in the tail that misses", || {
        assert!(text.contains("MISSED"))
    });
}

mod cpu_part_frame_times {
    use crate::bench::{self, Arms, FrameTime, Row, Table, Tail};

    /// One frame at 60 fps, in milliseconds.
    const ONE_FRAME_MS: f64 = 1000.0 / 60.0;

    /// Asserts that `check` panics: the check can fail.
    fn rejects(what: &str, check: impl FnOnce()) {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(check));
        assert!(
            outcome.is_err(),
            "the check passed on {what}, which it must reject"
        );
    }

    fn table(log: usize, rows: Vec<Row>) -> Table {
        Table { log, rows }
    }

    fn row(frame: &'static str, times: Vec<FrameTime>) -> Row {
        Row { frame, times }
    }

    fn cpu(layout_ms: f64) -> FrameTime {
        FrameTime {
            layout_ms,
            passes: 1,
            ..FrameTime::default()
        }
    }

    fn waited(layout_ms: f64, wait_ms: f64) -> FrameTime {
        FrameTime {
            wait_ms,
            ..cpu(layout_ms)
        }
    }

    fn judged(t: &Table) -> (bool, bool) {
        (t.meets_target(), bench::render_table(t).contains("MISSED"))
    }

    // --- The gate: the CPU part, every part of it, and none of the wait --------------------------------------------------

    #[test]
    fn the_wait_is_not_judged() {
        assert!((bench::TARGET_MS - ONE_FRAME_MS).abs() < 1e-12, "16.7 ms");
        // A frame whose CPU part is 1 ms and whose wait on the device is far past a frame: met.
        let t = table(0, vec![row("open: click", vec![waited(1.0, 200.0)])]);
        assert_eq!(judged(&t), (true, false), "{}", bench::render_table(&t));
        // Control: judged on the whole frame, the earlier whole-frame rule, the same table misses.
        let whole = t.rows[0].times[0].total_ms();
        rejects("the whole frame judged", || assert!(whole < ONE_FRAME_MS));
    }

    #[test]
    fn each_part_of_the_cpu_is_judged() {
        // Egui's passes, the log's filter and rows, tessellation, and the CPU's work through wgpu. Each alone at one
        // frame misses; each just under it, with any wait, is met.
        type Set = fn(&mut FrameTime, f64);
        let parts: [(&str, Set); 5] = [
            ("layout", |f, v| f.layout_ms = v),
            ("filter", |f, v| f.filter_ms = v),
            ("rows", |f, v| f.rows_ms = v),
            ("tessellate", |f, v| f.tessellate_ms = v),
            ("submit", |f, v| f.submit_ms = v),
        ];
        for (name, set) in parts {
            let mut at = FrameTime {
                wait_ms: 0.0,
                ..FrameTime::default()
            };
            set(&mut at, ONE_FRAME_MS);
            assert_eq!(at.cpu_ms(), ONE_FRAME_MS, "{name} in the CPU part");
            let t = table(1_000, vec![row("close: click", vec![at])]);
            assert_eq!(judged(&t), (false, true), "{name} at one frame");
            let mut under = FrameTime {
                wait_ms: 50.0,
                ..FrameTime::default()
            };
            set(&mut under, ONE_FRAME_MS - 0.01);
            let t = table(1_000, vec![row("close: click", vec![under])]);
            assert_eq!(judged(&t), (true, false), "{name} under one frame");
        }
        // The parts add: two halves of a frame miss together, though each alone is met.
        let halves = FrameTime {
            layout_ms: ONE_FRAME_MS / 2.0,
            submit_ms: ONE_FRAME_MS / 2.0,
            ..FrameTime::default()
        };
        let t = table(0, vec![row("open: click", vec![halves])]);
        assert_eq!(judged(&t), (false, true), "the parts' sum");
        // The wait is not in it, and the whole frame is the CPU part and the wait.
        let f = FrameTime {
            layout_ms: 1.0,
            filter_ms: 2.0,
            rows_ms: 3.0,
            tessellate_ms: 4.0,
            submit_ms: 5.0,
            wait_ms: 6.0,
            passes: 1,
        };
        assert!((f.cpu_ms() - 15.0).abs() < 1e-12, "{}", f.cpu_ms());
        assert!((f.total_ms() - 21.0).abs() < 1e-12, "{}", f.total_ms());
        rejects("the wait in the CPU part", || {
            assert!((f.cpu_ms() - 21.0).abs() < 1e-12)
        });
    }

    #[test]
    fn the_slowest_cpu_part_of_any_frame_is_judged() {
        // A row's slowest whole frame, by its wait, has a small CPU part; another cycle of the same row has the larger CPU
        // part. The rule is the frame whose CPU part is largest, of every frame measured, not the row's slowest whole frame.
        let t = table(
            CONSOLE_ROWS,
            vec![
                row("closed, before", vec![cpu(2.0), cpu(3.0)]),
                row("open: click", vec![waited(1.0, 100.0), cpu(17.0)]),
            ],
        );
        assert_eq!(judged(&t), (false, true), "{}", bench::render_table(&t));
        assert_eq!(t.worst_cpu(), ("open: click", 17.0));
        // Control: the row's slowest whole frame is the one that waited, which would pass.
        let slowest = t.rows[1].slowest();
        rejects("the row's slowest whole frame judged", || {
            assert!(slowest.cpu_ms() >= ONE_FRAME_MS)
        });
        // Any cycle, any row: the last cycle of the first row.
        let t = table(
            0,
            vec![
                row("closed, before", vec![cpu(1.0), cpu(1.0), cpu(16.7)]),
                row("open: click", vec![cpu(5.0)]),
            ],
        );
        assert_eq!(judged(&t), (false, true), "the last cycle");
    }

    /// `CONSOLE_ROWS`, largest log.
    const CONSOLE_ROWS: usize = crate::app::CONSOLE_ROWS;

    #[test]
    fn every_size_is_judged_in_the_report() {
        // In every table, at every log size: one size's miss is the report's, whatever the others.
        let arm = |log: usize, worst: f64| Arms {
            action: table(log, vec![row("open: click", vec![cpu(1.0), cpu(worst)])]),
            control: table(log, vec![row("idle 1", vec![cpu(1.0), cpu(1.0)])]),
        };
        let met = bench::report(&[arm(0, 4.0), arm(1_000, 4.0), arm(CONSOLE_ROWS, 4.0)]);
        assert!(!met.contains("MISSED"), "{met}");
        for missing in 0..3 {
            let arms: Vec<Arms> = bench::LOG_SIZES
                .iter()
                .enumerate()
                .map(|(i, &log)| arm(log, if i == missing { 20.0 } else { 4.0 }))
                .collect();
            let text = bench::report(&arms);
            assert_eq!(text.matches("MISSED").count(), 1, "size {missing}: {text}");
        }
    }

    // --- The wait is reported ---------------------------------------------------------------------------------------------

    #[test]
    fn each_rows_wait_and_the_slowest_whole_frame_are_reported() {
        let t = table(
            1_000,
            vec![
                row("closed, before", vec![waited(1.25, 3.5)]),
                row("open: click", vec![waited(2.0, 41.75)]),
            ],
        );
        let text = bench::render_table(&t);
        // Each row's wait, on its own line.
        let line = |frame: &str| -> String {
            text.lines()
                .find(|l| l.starts_with(frame))
                .unwrap_or_else(|| panic!("no row {frame} in {text}"))
                .to_string()
        };
        assert!(line("closed, before").contains("3.50"), "{text}");
        assert!(line("open: click").contains("41.75"), "{text}");
        // The slowest whole frame, 43.75 ms, and that frame's wait, 41.75 ms; yet the CPU part is met.
        assert!(text.contains("43.75"), "{text}");
        assert!(!text.contains("MISSED"), "{text}");
        assert_eq!(t.slowest_whole().0, "open: click");
        assert_eq!(t.slowest_whole().1.wait_ms, 41.75);
        // Control: a table without the wait shows none of it.
        let none = bench::render_table(&table(
            1_000,
            vec![
                row("closed, before", vec![cpu(1.25)]),
                row("open: click", vec![cpu(2.0)]),
            ],
        ));
        rejects("a wait reported where there was none", || {
            assert!(none.contains("41.75"))
        });
    }

    // --- The control comparison: counted, Fisher's p, and no gate --------------------------------------------------------

    #[test]
    fn fishers_one_sided_p_matches_the_hypergeometric_tail() {
        // Exact values of the hypergeometric's upper tail, P(X >= a) for X the first group's share of the a + c hits.
        let cases: [((usize, usize, usize, usize), f64); 6] = [
            // Fisher's tea: 3 of 4 against 1 of 4: (C(4,3)C(4,1) + C(4,4)C(4,0)) / C(8,4) = 17/70.
            ((3, 4, 1, 4), 17.0 / 70.0),
            // 3 of 10 against 0 of 10: C(17,7) / C(20,10) = 120/1140.
            ((3, 10, 0, 10), 120.0 / 1140.0),
            // 1 of 10 against 1 of 10: 1 - C(18,10)/C(20,10).
            ((1, 10, 1, 10), 1.0 - 43_758.0 / 184_756.0),
            // None in the action arm: certain.
            ((0, 10, 4, 10), 1.0),
            ((0, 120, 0, 120), 1.0),
            // All the hits in the action arm, 2 of 3 against 0 of 3: C(2,2)C(4,1) / C(6,3) = 4/20.
            ((2, 3, 0, 3), 4.0 / 20.0),
        ];
        for ((a, n1, c, n2), want) in cases {
            let p = bench::fisher_greater(a, n1, c, n2);
            assert!(
                (p - want).abs() < 1e-9,
                "({a},{n1},{c},{n2}): {p}, not {want}"
            );
        }
        // One-sided: more in the action arm lowers p; the same counts the other way round do not give the same p.
        let more = bench::fisher_greater(4, 4, 0, 4);
        let fewer = bench::fisher_greater(0, 4, 4, 4);
        assert!((more - 1.0 / 70.0).abs() < 1e-9, "{more}");
        assert!((fewer - 1.0).abs() < 1e-9, "{fewer}");
        rejects("a two-sided p", || {
            assert!((more - 2.0 / 70.0).abs() < 1e-9)
        });
    }

    #[test]
    fn the_arms_count_whole_frames_at_or_over_each_limit() {
        assert_eq!(bench::TAIL_MS, 10.0, "lesser limit");
        // Whole frames, the wait in them: the misses the comparison counts were in the wait. A frame at a limit counts.
        let action = table(
            0,
            vec![
                row("open: click", vec![cpu(5.0), cpu(10.0), cpu(9.999)]),
                row("close: click", vec![waited(1.0, 30.0), cpu(ONE_FRAME_MS)]),
            ],
        );
        let control = table(
            0,
            vec![
                row("idle 1", vec![cpu(1.0), cpu(1.0), cpu(1.0)]),
                row("idle 2", vec![waited(1.0, 11.0), cpu(1.0)]),
            ],
        );
        assert_eq!(
            action.at_or_over(ONE_FRAME_MS),
            2,
            "the target and the wait"
        );
        assert_eq!(action.at_or_over(10.0), 3);
        assert_eq!(control.at_or_over(ONE_FRAME_MS), 0);
        assert_eq!(control.at_or_over(10.0), 1);
        // Over every size's two arms, against every frame measured.
        let arms = [
            Arms {
                action: action.clone(),
                control: control.clone(),
            },
            Arms { action, control },
        ];
        let tail = Tail::of(&arms, 10.0);
        assert_eq!(tail.action, (6, 10));
        assert_eq!(tail.control, (2, 10));
        assert!((tail.p() - bench::fisher_greater(6, 10, 2, 10)).abs() < 1e-12);
        let tail = Tail::of(&arms, ONE_FRAME_MS);
        assert_eq!((tail.action, tail.control), ((4, 10), (0, 10)));
        rejects("a frame at the limit not counted", || {
            assert_eq!(arms[0].action.at_or_over(10.0), 2)
        });
    }

    #[test]
    fn the_comparison_is_reported_and_is_no_gate() {
        // The action arm's tail far past the control's, all of it in the wait: p small, every CPU part met. The report
        // gives the counts and p at both limits, and nothing in it fails.
        let action = |log| {
            table(
                log,
                vec![row(
                    "open: click",
                    vec![
                        waited(1.0, 40.0),
                        waited(1.0, 40.0),
                        waited(1.0, 40.0),
                        cpu(1.0),
                    ],
                )],
            )
        };
        let control = |log| table(log, vec![row("idle 1", vec![cpu(1.0); 4])]);
        let arms: Vec<Arms> = bench::LOG_SIZES
            .iter()
            .map(|&log| Arms {
                action: action(log),
                control: control(log),
            })
            .collect();
        let p = Tail::of(&arms, ONE_FRAME_MS).p();
        assert!(p < 0.001, "{p}");
        let text = bench::report(&arms);
        assert!(!text.contains("MISSED"), "the comparison gated: {text}");
        assert!(text.contains("Fisher"), "{text}");
        assert!(text.contains(&format!("{p:.3}")), "p {p:.3} in {text}");
        for limit in ["16.7", "10.0"] {
            assert!(
                text.lines()
                    .any(|l| l.contains("Fisher") && l.contains(limit) && l.contains("9 of 12")),
                "{limit}: {text}"
            );
        }
        // Control: the same report on a CPU part over the target is a miss, so the report can fail.
        let mut over = arms.clone();
        over[1].action.rows[0].times[3] = cpu(18.0);
        rejects("a report with a CPU miss", || {
            assert!(!bench::report(&over).contains("MISSED"))
        });
    }

    // --- A real draw: its CPU work and its wait apart ---------------------------------------------------------------------

    #[test]
    fn a_draw_on_the_device_splits_its_cpu_from_its_wait() {
        let canvas = crate::cli::mock::canvas_flagging(None).expect("the mock's device");
        let arms = bench::measure_arms(&[0, 1_000], 1, Some(canvas));
        for arm in &arms {
            for t in [&arm.action, &arm.control] {
                for r in &t.rows {
                    for f in &r.times {
                        assert!(f.submit_ms > 0.0, "log {} {}: no submit", t.log, r.frame);
                        assert!(f.wait_ms >= 0.0, "log {} {}", t.log, r.frame);
                        assert!(
                            (f.total_ms() - f.cpu_ms() - f.wait_ms).abs() < 1e-9,
                            "log {} {}",
                            t.log,
                            r.frame
                        );
                    }
                }
            }
            // The control arm: no console, no input; the action arm draws the console's rows.
            assert!(
                arm.control
                    .rows
                    .iter()
                    .flat_map(|r| &r.times)
                    .all(|f| f.filter_ms == 0.0 && f.rows_ms == 0.0),
                "log {}: the control drew the console",
                arm.action.log
            );
            let action_rows: f64 = arm
                .action
                .rows
                .iter()
                .flat_map(|r| &r.times)
                .map(|f| f.rows_ms)
                .sum();
            assert!(
                action_rows > 0.0,
                "log {}: the action drew no console",
                arm.action.log
            );
            rejects("an action arm with no console", || {
                assert!(action_rows == 0.0)
            });
            // The same frames in both arms.
            let count = |t: &Table| t.rows.iter().map(|r| r.times.len()).sum::<usize>();
            assert_eq!(count(&arm.action), count(&arm.control));
        }
        // Control: without a device there is no submit, so the check above can fail.
        let none = bench::measure_arms(&[0], 1, None);
        let submit = none[0].action.rows[0].times[0].submit_ms;
        rejects("a run with no device submitting", || assert!(submit > 0.0));
    }
}
