//! The page's end of the membrane, on Node: `web_membrane.mjs` runs the real `input.js`, `membrane.js` and `inspector.js`
//! with a stub worker. Each control runs it on the file with one thing undone. The engine's end is engine's `membrane`
//! tests. Pass criteria, written before the runs, all exact:
//!
//! - `sab_coalesce`: 500 pointer moves in one frame leave one whole state in shared memory and post nothing.
//! - `boot_selects_backend`: without isolation, or without `SharedArrayBuffer`, the page posts; with both it shares.
//! - `posted_once_a_frame`: 500 moves in one frame are one message, the newest state.
//! - `transports_equal`: one script of moves, gestures and edits stamps each edit with the same cells on both.
//! - `slow_drag_keeps_its_fractions`: 100,000 steps of a third of a cell's least step total what they sum to.
//! - `canvas_once`: the canvas is transferred once, and a second hand-over is refused.
//! - `inspector_latest_wins`: of three requests, the first marching, the second is never sent, and only the third answered;
//!   the first is told to stop.
//! - `period_runs_from_the_post`: the engine is told when a snapshot was posted, not when its frame began.
//! - `snapshots_resume_after_a_refusal`: a refused snapshot is said once and the next that fits is posted; a trap ends it.
//! - The cells and their scale are the engine's own.

use std::sync::atomic::{AtomicU32, Ordering};

use engine::wasm::input::{Cell, SCALE};
use validation::negative_control;

static RUNS: AtomicU32 = AtomicU32::new(0);

type Undone<'a> = (&'a str, &'a str, &'a str);

/// Runs `scenario` with each `(file, from, to)` applied, and gives what it printed.
fn run(scenario: &str, edits: &[Undone]) -> String {
    let tests = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let dir = validation::scratch_path!(format!(
        "web-membrane-{}-{}",
        std::process::id(),
        RUNS.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).expect("the scratch directory");
    for file in [
        "input.js",
        "membrane.js",
        "inspector.js",
        "engine-worker.js",
    ] {
        let from = tests.join("../../web/skeleton").join(file);
        let mut text = std::fs::read_to_string(from).expect("a page script");
        for (_, from, to) in edits.iter().filter(|(name, ..)| *name == file) {
            assert!(text.contains(from), "`{from}` is not in {file}");
            text = text.replace(from, to);
        }
        std::fs::write(dir.join(file), text).expect("a scratch script");
    }
    std::fs::write(dir.join("package.json"), "{ \"type\": \"module\" }").expect("a scratch script");
    let output = std::process::Command::new("node")
        .arg(tests.join("web_membrane.mjs"))
        .arg(&dir)
        .arg(scenario)
        .output()
        .expect("node, which the page's runner needs too");
    std::fs::remove_dir_all(&dir).expect("the scratch directory");
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{scenario}: {error}");
    String::from_utf8_lossy(&output.stdout).into_owned()
}

macro_rules! scenario {
    ($name:ident, $control:literal, expected = $expected:literal, $edit:expr) => {
        #[test]
        fn $name() {
            run(stringify!($name), &[]);
        }

        negative_control!($name, $control, expected = $expected, {
            run(stringify!($name), &[$edit]);
        });
    };
}

scenario!(
    sab_coalesce,
    "a message for every move",
    expected = "500 moves posted 500 messages",
    (
        "input.js",
        "transport === \"posted\" && !waiting",
        "(post(), false)"
    )
);

scenario!(
    boot_selects_backend,
    "a page that never looks at its isolation",
    expected = "not isolated, it chose shared",
    ("input.js", "scope.crossOriginIsolated === true && ", "")
);

scenario!(
    posted_once_a_frame,
    "a message for every move",
    expected = "500 moves posted 500 messages",
    ("input.js", "scope.requestAnimationFrame(post)", "post()")
);

scenario!(
    transports_equal,
    "a posted page that does not count its edits",
    expected = "edit 0 differs",
    (
        "input.js",
        "set(\"edits\", (Atomics.load(cells, AT.edits) + 1) | 0)",
        "set(\"edits\", transport === \"shared\" ? Atomics.load(cells, AT.edits) + 1 : 0)"
    )
);

scenario!(
    slow_drag_keeps_its_fractions,
    "each step rounded to the cell's least",
    expected = "the drag totals 0",
    (
        "input.js",
        "totals[name] += by * SCALE",
        "totals[name] += Math.round(by * SCALE)"
    )
);

scenario!(
    canvas_once,
    "a second hand-over let through",
    expected = "the canvas was handed over twice",
    ("membrane.js", "handed = true;", "")
);

scenario!(
    period_runs_from_the_post,
    "the engine is not told of the post",
    expected = "the engine was told of a post at: none",
    ("engine-worker.js", "engine_posted(performance.now());", "")
);

scenario!(
    snapshots_resume_after_a_refusal,
    "a refusal ends the frame loop",
    expected = "after an edit that fits: nothing",
    ("engine-worker.js", "refusing = true;", "return;")
);

scenario!(
    inspector_latest_wins,
    "a stale answer let through",
    expected = "answered: 1,3",
    ("inspector.js", "if (id !== last) return;", "")
);

/// The page's cells, as Node prints them, against the engine's.
fn check_layout(edits: &[Undone]) {
    let page = run("layout", edits);
    let names: Vec<&str> = Cell::ALL.iter().map(|(_, name)| *name).collect();
    for (at, (cell, name)) in Cell::ALL.iter().enumerate() {
        assert_eq!(*cell as usize, at, "{name} is out of its place");
    }
    assert_eq!(
        page.trim(),
        format!("{} {SCALE}", names.join(",")),
        "the page's cells are not the engine's"
    );
}

#[test]
fn cells_are_the_engines() {
    check_layout(&[]);
}

negative_control!(
    cells_are_the_engines,
    "two cells exchanged on the page",
    expected = "the page's cells are not the engine's",
    check_layout(&[(
        "input.js",
        "\"panX\", \"panY\", \"zoom\"",
        "\"panY\", \"panX\", \"zoom\""
    )])
);
