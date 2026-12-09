//! The skeleton's fallback (a worker layout that fails before its first frame has returned gives way
//! to the main thread, leaving none of its forwards behind. `web_skeleton_fallback.mjs` runs the real `worker.js` and
//! `loader.js` on Node, with a stub `gui.js` and a stub page; each control runs it on the file with the fix undone.

use std::sync::atomic::{AtomicU32, Ordering};

use validation::negative_control;

static RUNS: AtomicU32 = AtomicU32::new(0);

/// Runs `scenario` on the skeleton's scripts with each `(file, from, to)` edit applied, panicking with what it reports.
fn run(scenario: &str, edits: &[(&str, &str, &str)]) {
    let tests = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let skeleton = tests.join("../../web/skeleton");
    let dir = validation::scratch_path!(format!(
        "web-fallback-{}-{}",
        std::process::id(),
        RUNS.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).expect("the scratch directory");
    for file in ["worker.js", "loader.js"] {
        let mut text = std::fs::read_to_string(skeleton.join(file)).expect("a skeleton script");
        for (_, from, to) in edits.iter().filter(|(name, ..)| *name == file) {
            assert!(
                text.contains(from),
                "the control's `{from}` is not in {file}"
            );
            text = text.replace(from, to);
        }
        std::fs::write(dir.join(file), text).expect("a scratch script");
    }
    let output = std::process::Command::new("node")
        .arg(tests.join("web_skeleton_fallback.mjs"))
        .arg(&dir)
        .arg(scenario)
        .output()
        .expect("node, which the skeleton's runner needs too");
    std::fs::remove_dir_all(&dir).expect("the scratch directory");
    assert!(
        output.status.success(),
        "{scenario}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// `started` posted as the app is made, before any frame: the old order.
#[cfg(feature = "controls")]
const STARTED_EARLY: (&str, &str, &str) = (
    "worker.js",
    "  early.splice(0).forEach(call);\n",
    "  early.splice(0).forEach(call);\n  self.postMessage({ type: \"started\" });\n",
);

#[test]
fn worker_started_after_first_frame() {
    run("worker_started_after_first_frame", &[]);
}

negative_control!(
    worker_started_after_first_frame,
    "started posted before any frame",
    expected = "started was posted before any frame ran",
    run("worker_started_after_first_frame", &[STARTED_EARLY])
);

#[test]
fn worker_first_frame_failure_is_not_started() {
    run("worker_first_frame_failure_is_not_started", &[]);
}

negative_control!(
    worker_first_frame_failure_is_not_started,
    "started posted before a first frame that fails",
    expected = "a first frame that failed was reported as started",
    run(
        "worker_first_frame_failure_is_not_started",
        &[STARTED_EARLY]
    )
);

#[test]
fn worker_later_frame_failure_follows_started() {
    run("worker_later_frame_failure_follows_started", &[]);
}

negative_control!(
    worker_later_frame_failure_follows_started,
    "started never posted",
    expected = "the second frame failed, and it posted: failed",
    run(
        "worker_later_frame_failure_follows_started",
        &[(
            "worker.js",
            "self.postMessage({ type: \"started\" });",
            "void 0;"
        )]
    )
);

#[test]
fn worker_start_failure_is_not_started() {
    run("worker_start_failure_is_not_started", &[]);
}

negative_control!(
    worker_start_failure_is_not_started,
    "started posted on a start that failed",
    expected = "the start failed, and it posted: started,failed",
    run(
        "worker_start_failure_is_not_started",
        &[(
            "worker.js",
            "async function start({",
            "async function start(args) { self.postMessage({ type: \"started\" }); return begin(args); }\nasync function begin({"
        )]
    )
);

/// One edit of `loader.js`.
#[cfg(feature = "controls")]
const fn loader<'a>(from: &'a str, to: &'a str) -> [(&'a str, &'a str, &'a str); 1] {
    [("loader.js", from, to)]
}

const MODULE_BYTES: &str = "loader_hands_init_the_module_bytes";

#[test]
fn loader_hands_init_the_module_bytes() {
    run(MODULE_BYTES, &[]);
}

negative_control!(
    loader_hands_init_the_module_bytes,
    "the loader hands init() a constructed Response, as the build that failed in Safari did",
    expected = "not the module's bytes",
    run(
        MODULE_BYTES,
        &loader(
            "    at += chunk.byteLength;\n  }\n  return bytes;",
            "    at += chunk.byteLength;\n  }\n  return new Response(bytes);"
        )
    )
);

const FAILED: &str = "loader_failed_worker_gives_up_its_forwards";

#[test]
fn loader_failed_worker_gives_up_its_forwards() {
    run(FAILED, &[]);
}

mod failed_input_stays {
    use super::*;
    negative_control!(
        loader_failed_worker_gives_up_its_forwards,
        "the hidden input not removed",
        expected = "the hidden input stays",
        run(FAILED, &loader("    ime.remove();\n", ""))
    );
}

mod failed_observer_stays {
    use super::*;
    negative_control!(
        loader_failed_worker_gives_up_its_forwards,
        "the ResizeObserver not disconnected",
        expected = "the ResizeObserver stays",
        run(FAILED, &loader("    resized.disconnect();\n", ""))
    );
}

mod failed_keys_stay {
    use super::*;
    negative_control!(
        loader_failed_worker_gives_up_its_forwards,
        "the window's keydown listener left in place",
        expected = "the window's keydown is still forwarded",
        run(
            FAILED,
            &loader(
                "addEventListener(\"keydown\", key(true), { signal });",
                "addEventListener(\"keydown\", key(true));"
            )
        )
    );
}

mod failed_focus_stays {
    use super::*;
    negative_control!(
        loader_failed_worker_gives_up_its_forwards,
        "the window's focus listener left in place",
        expected = "the window's focus is still forwarded",
        run(
            FAILED,
            &loader(
                "addEventListener(\"focus\", () => { ime.focus(); post(\"focus\", true); }, { signal });",
                "addEventListener(\"focus\", () => { ime.focus(); post(\"focus\", true); });"
            )
        )
    );
}

mod failed_canvas_stays {
    use super::*;
    negative_control!(
        loader_failed_worker_gives_up_its_forwards,
        "the old canvas's press listener left in place",
        expected = "the canvas's pointerdown is still forwarded",
        run(
            FAILED,
            &loader(
                "canvas.addEventListener(\"pointerdown\", button(true), { signal });",
                "canvas.addEventListener(\"pointerdown\", button(true));"
            )
        )
    );
}

mod failed_no_focus {
    use super::*;
    negative_control!(
        loader_failed_worker_gives_up_its_forwards,
        "the fallback's canvas not focused",
        expected = "the fallback's canvas does not hold the keyboard",
        run(FAILED, &loader("  canvas.focus();\n", ""))
    );
}

#[test]
fn loader_broken_worker_gives_up_its_forwards() {
    run("loader_broken_worker_gives_up_its_forwards", &[]);
}

negative_control!(
    loader_broken_worker_gives_up_its_forwards,
    "failed stops the worker but keeps the forwards",
    expected = "the hidden input stays",
    run(
        "loader_broken_worker_gives_up_its_forwards",
        &loader(
            "      clearTimeout(timer);\n      stop();\n",
            "      clearTimeout(timer);\n      worker.terminate();\n"
        )
    )
);

#[test]
fn loader_timed_out_worker_gives_up_its_forwards() {
    run("loader_timed_out_worker_gives_up_its_forwards", &[]);
}

negative_control!(
    loader_timed_out_worker_gives_up_its_forwards,
    "the timer stops the worker but keeps the forwards",
    expected = "the hidden input stays",
    run(
        "loader_timed_out_worker_gives_up_its_forwards",
        &loader(
            "      stop();\n      reject(",
            "      worker.terminate();\n      reject("
        )
    )
);

#[test]
fn loader_started_worker_keeps_its_forwards() {
    run("loader_started_worker_keeps_its_forwards", &[]);
}

negative_control!(
    loader_started_worker_keeps_its_forwards,
    "the forwards undone on the start",
    expected = "a key is not forwarded",
    run(
        "loader_started_worker_keeps_its_forwards",
        &loader(
            "          started = true;\n",
            "          started = true;\n          unforward();\n"
        )
    )
);

#[test]
fn loader_fatal_worker_gives_up_its_forwards() {
    run("loader_fatal_worker_gives_up_its_forwards", &[]);
}

negative_control!(
    loader_fatal_worker_gives_up_its_forwards,
    "a fatal failure keeps the forwards",
    expected = "the hidden input stays",
    run(
        "loader_fatal_worker_gives_up_its_forwards",
        &loader(
            "      clearTimeout(timer);\n      stop();\n",
            "      clearTimeout(timer);\n      worker.terminate();\n"
        )
    )
);

const ALTGRAPH: &str = "loader_altgraph_character_reaches_the_input";
#[cfg(feature = "controls")]
const KEYUP: &str = "      release(e.code, mods(e));\n      if (e.key === \"Meta\") {";
#[cfg(feature = "controls")]
const ALT_GR: &str = r#"const altGr = e.ctrlKey && !e.metaKey && e.getModifierState("AltGraph");"#;
#[cfg(feature = "controls")]
const CHARACTER: &str =
    r#"if (pressed && altGr && (e.key.length === 1 || e.key === "Dead")) return;"#;

#[test]
fn loader_altgraph_character_reaches_the_input() {
    run(ALTGRAPH, &[]);
}

mod altgraph_a_chord {
    use super::*;
    negative_control!(
        loader_altgraph_character_reaches_the_input,
        "AltGr's characters not told from chords, as Codex's finding traced",
        expected = "AltGr's `@` was cancelled",
        run(ALTGRAPH, &loader(CHARACTER, ""))
    );
}

mod altgraph_forwards_the_key {
    use super::*;
    negative_control!(
        loader_altgraph_character_reaches_the_input,
        "the input keeps AltGr's character, and its key goes on too: Ctrl+Alt+A, egui's select-all",
        expected = "for egui to read as Ctrl+Alt",
        run(
            ALTGRAPH,
            &loader(
                CHARACTER,
                r#"if (pressed && altGr && (e.key.length === 1 || e.key === "Dead")) { post("key", e.key, e.code, pressed, e.repeat, ...mods(e)); return; }"#
            )
        )
    );
}

mod ctrl_never_a_chord {
    use super::*;
    negative_control!(
        loader_altgraph_character_reaches_the_input,
        "any Ctrl taken for AltGr, not only under AltGraph",
        expected = "Ctrl+S was left to the page",
        run(
            ALTGRAPH,
            &loader(ALT_GR, "const altGr = e.ctrlKey && !e.metaKey;")
        )
    );
}

mod altgraph_excuses_meta {
    use super::*;
    negative_control!(
        loader_altgraph_character_reaches_the_input,
        "AltGraph excusing Cmd as well as Ctrl",
        expected = "Cmd+S under AltGraph was left to the page",
        run(
            ALTGRAPH,
            &loader(
                ALT_GR,
                r#"const altGr = e.ctrlKey && e.getModifierState("AltGraph");"#
            )
        )
    );
}

mod altgraph_takes_every_key {
    use super::*;
    negative_control!(
        loader_altgraph_character_reaches_the_input,
        "every key under AltGraph taken for a character",
        expected = "AltGr's Enter was left to the page",
        run(
            ALTGRAPH,
            &loader(CHARACTER, "if (pressed && altGr) return;")
        )
    );
}

mod altgraph_dead_key_a_chord {
    use super::*;
    negative_control!(
        loader_altgraph_character_reaches_the_input,
        "a dead key under AltGraph not taken for a character",
        expected = "AltGr's dead key was cancelled",
        run(
            ALTGRAPH,
            &loader(
                CHARACTER,
                "if (pressed && altGr && e.key.length === 1) return;"
            )
        )
    );
}

mod altgraph_swallows_a_release {
    use super::*;
    negative_control!(
        loader_altgraph_character_reaches_the_input,
        "the guard on keyup too, as code review 5777907216 F1 traced: a key held as AltGr goes down stays down in egui",
        expected = "Space's keyup under AltGraph did not reach the worker",
        run(
            ALTGRAPH,
            &loader(
                CHARACTER,
                r#"if (altGr && (e.key.length === 1 || e.key === "Dead")) return;"#
            )
        )
    );
}

mod altgraph_forwards_every_release {
    use super::*;
    negative_control!(
        loader_altgraph_character_reaches_the_input,
        "every keyup forwarded, not only those of a press that went on",
        expected = "for egui to read as Ctrl+Alt",
        run(
            ALTGRAPH,
            &loader(
                KEYUP,
                "      if (!down.get(e.code)?.size) post(\"key\", e.key, e.code, false, false, ...mods(e));\n      release(e.code, mods(e));\n      if (e.key === \"Meta\") {"
            )
        )
    );
}

mod release_under_the_layer_name {
    use super::*;
    negative_control!(
        loader_altgraph_character_reaches_the_input,
        "a release named by its own event: a known code alone, with the layer's name, lets another key up in egui",
        expected = "KeyQ came up as @",
        run(
            ALTGRAPH,
            &loader(
                KEYUP,
                "      if (down.get(e.code)?.size) post(\"key\", e.key, e.code, false, false, ...mods(e));\n      down.get(e.code)?.clear();\n      if (e.key === \"Meta\") {"
            )
        )
    );
}

const CMD_UP: &str = "loader_cmd_up_releases_what_the_browser_withholds";
#[cfg(feature = "controls")]
const TAKEN: &str = "      down.get(code).delete(name);\n";
#[cfg(feature = "controls")]
const SWEEP: &str = r#"if (e.key === "Meta") {"#;

#[test]
fn loader_cmd_up_releases_what_the_browser_withholds() {
    run(CMD_UP, &[]);
}

mod cmd_up_releases_nothing {
    use super::*;
    negative_control!(
        loader_cmd_up_releases_what_the_browser_withholds,
        "no release on Cmd's keyup, as gui review 5777993926 G1 traced: Cmd+Z leaves Z down in egui",
        expected = "z's release was lost with Cmd's keyup",
        run(CMD_UP, &loader(SWEEP, "if (false) {"))
    );
}

mod cmd_up_keeps_its_entries {
    use super::*;
    negative_control!(
        loader_cmd_up_releases_what_the_browser_withholds,
        "a key let go by Cmd left in the map",
        expected = "a late keyup released z again",
        run(CMD_UP, &loader(TAKEN, ""))
    );
}

mod cmd_up_takes_held_modifiers {
    use super::*;
    negative_control!(
        loader_cmd_up_releases_what_the_browser_withholds,
        "a modifier still held let go with Cmd, which loses its own keyup",
        expected = "Shift went up with Cmd while still held",
        run(
            CMD_UP,
            &loader(", (name) => e.getModifierState(name))", ")")
        )
    );
}

mod control_up_sweeps_too {
    use super::*;
    negative_control!(
        loader_cmd_up_releases_what_the_browser_withholds,
        "Control's keyup let go of what is held as well, which AltGr's release on Windows is",
        expected = "Control's keyup let a held key up early",
        run(
            CMD_UP,
            &loader(SWEEP, r#"if (e.key === "Meta" || e.key === "Control") {"#)
        )
    );
}

mod release_keeps_its_entry {
    use super::*;
    negative_control!(
        loader_altgraph_character_reaches_the_input,
        "a released key left in the map, as gui review 5777993926 G2 traced",
        expected = "a keyup whose press was dropped went on",
        run(ALTGRAPH, &loader(TAKEN, ""))
    );
}

const EVERY_PRESS: &str = "loader_every_press_is_released";
#[cfg(feature = "controls")]
const FRESH: &str = "    if (pressed && !e.repeat) release(e.code, mods(e));\n";
#[cfg(feature = "controls")]
const BLUR: &str =
    "    for (const code of down.keys()) release(code, [false, false, false, false]);\n";
#[cfg(feature = "controls")]
const FOCUS_LOST: &str = "    post(\"focus\", false);\n";

#[test]
fn loader_every_press_is_released() {
    run(EVERY_PRESS, &[]);
}

mod blur_releases_nothing {
    use super::*;
    negative_control!(
        loader_every_press_is_released,
        "no release at blur",
        expected = "a key held at blur was not released",
        run(EVERY_PRESS, &loader(BLUR, ""))
    );
}

mod blur_keeps_a_modifier {
    use super::*;
    negative_control!(
        loader_every_press_is_released,
        "blur's release with no event's modifiers to read",
        expected = "blur's release left a modifier on",
        run(
            EVERY_PRESS,
            &loader(
                "release(code, [false, false, false, false])",
                "release(code, [true, false, false, false])"
            )
        )
    );
}

mod blur_releases_after_the_focus {
    use super::*;
    negative_control!(
        loader_every_press_is_released,
        "the focus lost before the release, when egui has already cleared the key",
        expected = "blur's release came after the focus went",
        run(
            EVERY_PRESS,
            &[("loader.js", FOCUS_LOST, ""), ("loader.js", BLUR, "    post(\"focus\", false);\n    for (const code of down.keys()) release(code, [false, false, false, false]);\n")]
        )
    );
}

mod fresh_press_keeps_the_lost_release {
    use super::*;
    negative_control!(
        loader_every_press_is_released,
        "a fresh press of a held code taken as the same press",
        expected = "a fresh press did not release the press whose keyup was lost",
        run(EVERY_PRESS, &loader(FRESH, ""))
    );
}

mod repeat_counts_as_fresh {
    use super::*;
    negative_control!(
        loader_every_press_is_released,
        "the system's repeat taken for a fresh press",
        expected = "a repeat released its own key",
        run(
            EVERY_PRESS,
            &loader(FRESH, "    if (pressed) release(e.code, mods(e));\n")
        )
    );
}

mod one_name_a_code {
    use super::*;
    negative_control!(
        loader_every_press_is_released,
        "one name a code, the latest, as gui's and qa's route of `1` then `!` traced",
        expected = "Digit1 came up as: !",
        run(
            EVERY_PRESS,
            &loader(
                "      if (!down.has(e.code)) down.set(e.code, new Set());\n",
                "      down.set(e.code, new Set());\n"
            )
        )
    );
}

mod composing_keydown_goes_on {
    use super::*;
    negative_control!(
        loader_every_press_is_released,
        "a keydown inside a composition forwarded",
        expected = "a keydown inside a composition went on",
        run(
            EVERY_PRESS,
            &loader("    if (pressed && e.isComposing) return;\n", "")
        )
    );
}

mod frame_rate_record {
    //! Written from the verify details of the four web-skeleton requirements (systems, frame rate, text input, offline), not
    //! from the measurement runs. The four are `review checklist` requirements whose results are
    //! observations taken by hand-driven browsers on the deployed Pages site, which no Rust test can re-take; what a test can
    //! check is the form of the record those verify details ask for, in `docs/design/principia_systems_architecture.md` §3
    //! under "Measured on the v1 web skeleton": every frame-rate figure with its browser and version, window size,
    //! refresh rate and work time, the capped mark exactly where a figure is within 2% of its refresh rate, the mean being
    //! frames over the 30 s window; every text-input case present per browser, with only Safari's IME composition and
    //! cross-application paste allowed to read pending; the Pages URL and no local server; and where egui ran, per browser.
    use std::path::Path;

    use validation::negative_control;

    const DOC: &str = "docs/design/principia_systems_architecture.md";
    const START: &str = "**Measured on the Pages deploy of";
    const END: &str = "**The shared law on both membranes";

    fn section() -> String {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join(DOC);
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{DOC}: {e}"));
        let from = text.find(START).expect("no Pages measurement in §3");
        let to = from + text[from..].find(END).expect("§3's measurement has no end");
        text[from..to].to_owned()
    }

    /// The real section with `from` replaced by `to`, for a control; `from` must be there.
    #[cfg(feature = "controls")]
    fn edited(from: &str, to: &str) -> String {
        let text = section();
        assert!(text.contains(from), "the control's `{from}` is not in §3");
        text.replacen(from, to, 1)
    }

    /// A markdown table: its header cells, its rows' cells, and the prose paragraph headings before it.
    struct Table {
        header: Vec<String>,
        rows: Vec<Vec<String>>,
        /// The text of the section before the table.
        before: String,
    }

    impl Table {
        fn col(&self, name: &str) -> Option<usize> {
            self.header.iter().position(|h| h == name)
        }
    }

    fn cells(line: &str) -> Vec<String> {
        let inner = line.trim().trim_start_matches('|').trim_end_matches('|');
        inner.split('|').map(|c| c.trim().to_owned()).collect()
    }

    fn tables(text: &str) -> Vec<Table> {
        let mut out = Vec::new();
        let mut offset = 0;
        let mut current: Option<Table> = None;
        for line in text.split_inclusive('\n') {
            if line.trim_start().starts_with('|') {
                let row = cells(line);
                match current.as_mut() {
                    None => {
                        current = Some(Table {
                            header: row,
                            rows: Vec::new(),
                            before: text[..offset].to_owned(),
                        })
                    }
                    Some(t) => {
                        if !row
                            .iter()
                            .all(|c| c.chars().all(|ch| ch == '-' || ch == ':'))
                        {
                            t.rows.push(row);
                        }
                    }
                }
            } else if let Some(t) = current.take() {
                out.push(t);
            }
            offset += line.len();
        }
        out.extend(current);
        out
    }

    /// The browser a table is in: Safari's tables follow the "*Safari" paragraph.
    fn is_safari(t: &Table) -> bool {
        t.before.contains("*Safari ")
    }

    fn number(cell: &str, what: &str) -> Result<f64, String> {
        cell.split_whitespace()
            .next()
            .and_then(|w| w.parse::<f64>().ok())
            .ok_or_else(|| format!("{what} `{cell}` is not a number"))
    }

    /// The frame-rate verify: per browser, version, layout and window size, with the refresh rate, the mean and
    /// 5th-percentile fps of the 30 s window, each marked "capped" when within 2% of the refresh rate, the work time's
    /// mean and 95th percentile, of the pan and of idle, beside the native app.
    fn check_frame_rate(text: &str) -> Result<(), String> {
        if !text.contains("30 s after a 5 s warm-up") {
            return Err(
                "the frame rate's duration, 30 s after a 5 s warm-up, is not stated".into(),
            );
        }
        let mut seen = Vec::new();
        for t in tables(text)
            .iter()
            .filter(|t| t.col("Refresh, Hz").is_some())
        {
            let col = |n: &str| {
                t.col(n)
                    .ok_or(format!("frame-rate table has no `{n}` column"))
            };
            let (browser, layout, size, run) = (
                col("Browser, version")?,
                col("Layout")?,
                col("App size, pt")?,
                col("Run")?,
            );
            let (refresh, frames, mean, p5) = (
                col("Refresh, Hz")?,
                col("Frames")?,
                col("Mean fps")?,
                col("5th-percentile fps")?,
            );
            let (work, work95) = (col("Work mean, ms")?, col("Work p95, ms")?);
            for row in &t.rows {
                let name = &row[browser];
                let versioned =
                    name.starts_with("Native") || name.chars().any(|c| c.is_ascii_digit());
                if !versioned {
                    return Err(format!("a figure with no browser version: `{name}`"));
                }
                let dims: Vec<&str> = row[size].split(" × ").collect();
                if dims.len() != 2 || dims.iter().any(|d| d.parse::<u32>().is_err()) {
                    return Err(format!("a figure with no window size: `{}`", row[size]));
                }
                let r = number(&row[refresh], "refresh rate")?;
                let n = number(&row[frames], "frames")?;
                number(&row[work], "work mean")?;
                number(&row[work95], "work p95")?;
                for (c, what) in [(mean, "mean"), (p5, "5th percentile")] {
                    let x = number(&row[c], what)?;
                    let within = ((x - r) / r).abs() <= 0.02;
                    let marked = row[c].contains("capped");
                    if within != marked {
                        return Err(format!(
                            "capped mark wrong: {name} {} {} {what} `{}` against refresh {r}",
                            row[layout], row[run], row[c]
                        ));
                    }
                }
                let m = number(&row[mean], "mean")?;
                if (m - n / 30.0).abs() > 0.006 {
                    return Err(format!(
                        "the mean {m} is not {n} frames over 30 s ({name} {} {})",
                        row[layout], row[run]
                    ));
                }
                let family = name
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .trim_end_matches(',');
                seen.push(format!("{family}/{}/{}", row[layout], row[run]));
            }
        }
        for need in [
            "Chrome/worker/pan",
            "Chrome/worker/idle",
            "Chrome/main/pan",
            "Chrome/main/idle",
            "Safari/worker/pan",
            "Safari/worker/idle",
            "Safari/main/pan",
            "Safari/main/idle",
            "Native/native/pan",
            "Native/native/idle",
        ] {
            if !seen.iter().any(|s| s == need) {
                return Err(format!("missing frame-rate row {need}"));
            }
        }
        Ok(())
    }

    #[test]
    fn frame_rate_record() {
        check_frame_rate(&section()).unwrap();
    }

    negative_control!(
        frame_rate_record,
        "a capped Chrome mean with its mark dropped",
        expected = "capped mark wrong",
        check_frame_rate(&edited("| 120.00 capped | 110.13 |", "| 120.00 | 110.13 |")).unwrap()
    );

    /// The uncapped direction: a figure more than 2% from its refresh rate marked capped.
    #[test]
    fn uncapped_figure_not_marked() {
        check_frame_rate(&section()).unwrap();
    }

    negative_control!(
        uncapped_figure_not_marked,
        "Safari's worker pan mean, 2.2% above its refresh rate, marked capped",
        expected = "capped mark wrong",
        check_frame_rate(&edited("| 61.27 | 58.62 |", "| 61.27 capped | 58.62 |")).unwrap()
    );

    /// The mean fps is the frames presented in the 30 s window over its duration (the frame-rate verify).
    #[test]
    fn mean_is_frames_over_window() {
        check_frame_rate(&section()).unwrap();
    }

    negative_control!(
        mean_is_frames_over_window,
        "native pan's frame count changed",
        expected = "frames over 30 s",
        check_frame_rate(&edited(
            "| 3584 | 119.47 capped |",
            "| 3484 | 119.47 capped |"
        ))
        .unwrap()
    );

    /// A figure with no window size or browser version fails the review (the frame-rate controls).
    #[test]
    fn figures_carry_version_and_size() {
        check_frame_rate(&section()).unwrap();
    }

    negative_control!(
        figures_carry_version_and_size,
        "a Safari row's version removed",
        expected = "no browser version",
        check_frame_rate(&edited(
            "| Safari 27.0.1 | main | 1440 × 848 | pan |",
            "| Safari | main | 1440 × 848 | pan |"
        ))
        .unwrap()
    );

    /// The text-input verify: per browser and layout, ASCII typing, a non-ASCII character, an IME composition, copy out and
    /// paste in (between the field and another application), each with its mechanism and permission prompt; only Safari's
    /// IME composition and paste from another application may read "pending (the human's)", and no cell "by hand".
    fn check_text_input(text: &str) -> Result<(), String> {
        let mut browsers = Vec::new();
        for t in tables(text)
            .iter()
            .filter(|t| t.header.first().is_some_and(|h| h == "Case"))
        {
            let safari = is_safari(t);
            let prompt = t
                .col("Permission prompt")
                .ok_or("a text-input table with no permission prompt column")?;
            if t.header.len() < 4 {
                return Err("a text-input table without both layouts".into());
            }
            let find = |pred: &dyn Fn(&str) -> bool, what: &str| {
                t.rows.iter().find(|r| pred(&r[0])).ok_or(format!(
                    "{} has no {what} case",
                    if safari { "Safari" } else { "Chrome" }
                ))
            };
            find(&|c| c.starts_with("ASCII"), "ASCII typing")?;
            find(&|c| c.starts_with("Non-ASCII"), "non-ASCII")?;
            find(&|c| c.contains("IME composition"), "IME composition")?;
            find(&|c| c.contains("Copy"), "copy out")?;
            find(
                &|c| c.to_lowercase().contains("paste from another application"),
                "cross-application paste",
            )?;
            for row in &t.rows {
                // A human cell may read pending, and its row's prompt may then be empty; once the human's result is
                // entered, the row is held to the same form as every other row.
                let human_cell = safari
                    && (row[0].contains("IME composition")
                        || row[0].contains("paste from another application"))
                    && row.iter().any(|c| c == "pending (the human's)");
                let human_row = safari
                    && (row[0].contains("IME composition")
                        || row[0].contains("paste from another application"));
                for (i, cell) in row.iter().enumerate().skip(1) {
                    let pending = cell.contains("pending") || cell.contains("by hand");
                    if pending && !(human_row && cell == "pending (the human's)") {
                        return Err(format!(
                        "a pending or by-hand cell that a script can drive: `{}` reads `{cell}`",
                        row[0]
                    ));
                    }
                    if !human_cell && cell.is_empty() {
                        return Err(format!("`{}` has an empty cell", row[0]));
                    }
                    if !human_cell && i == prompt && cell.is_empty() {
                        return Err(format!("`{}` has no permission prompt", row[0]));
                    }
                }
            }
            browsers.push(safari);
        }
        if !(browsers.contains(&true) && browsers.contains(&false)) {
            return Err("text input is not recorded for both Chrome and Safari".into());
        }
        Ok(())
    }

    #[test]
    fn text_input_record() {
        check_text_input(&section()).unwrap();
    }

    negative_control!(
        text_input_record,
        "Safari's scriptable non-ASCII worker cell marked pending",
        expected = "a script can drive",
        check_text_input(&edited(
            "| Non-ASCII, \"é ß Ω 日本\" | works | works |",
            "| Non-ASCII, \"é ß Ω 日本\" | pending (the human's) | works |"
        ))
        .unwrap()
    );

    /// Safari's IME composition and cross-application paste cells, now entered, are held to the full form: each layout
    /// cell and the permission prompt filled, so a result blanked out of the record fails.
    #[test]
    fn safari_human_cells_entered_in_full() {
        check_text_input(&section()).unwrap();
    }

    negative_control!(
    safari_human_cells_entered_in_full,
    "Safari's entered IME composition worker cell blanked",
    expected = "has an empty cell",
    check_text_input(&edited(
        "(by System Events key events, below) | works: the IME composes on the hidden input; the text in progress is not drawn in the field, and the IME's candidate window opens at the page's top-left corner, where that 1 px input sits; \"日本\" committed and read back |",
        "(by System Events key events, below) |  |"
    ))
    .unwrap()
);

    /// The same for the cross-application paste row's permission prompt.
    #[test]
    fn safari_paste_prompt_entered() {
        check_text_input(&section()).unwrap();
    }

    negative_control!(
    safari_paste_prompt_entered,
    "Safari's entered cross-application paste prompt blanked",
    expected = "has an empty cell",
    check_text_input(&edited(
        "| works: read back \"café — test 123\" | none: no paste callout or prompt in the screenshot after Cmd+V |",
        "| works: read back \"café — test 123\" | |"
    ))
    .unwrap()
);

    /// Every case is present per browser.
    #[test]
    fn text_input_cases_present() {
        check_text_input(&section()).unwrap();
    }

    negative_control!(
        text_input_cases_present,
        "Chrome's IME composition row removed",
        expected = "has no IME composition case",
        check_text_input(&edited(
            "| An IME composition, \"にほ\"",
            "| A composed input, \"にほ\""
        ))
        .unwrap()
    );

    /// The deployed-site verify: taken on the deployed Pages URL, never a local server; the service worker active and
    /// unregistered; `crossOriginIsolated`, `SharedArrayBuffer` and the wasm-threads probe recorded, per browser; the
    /// service worker served from the site's own origin.
    fn check_isolation(text: &str) -> Result<(), String> {
        const PAGES: &str = "https://ma1achy.github.io/Principia/";
        if !text.contains(PAGES) {
            return Err("the record does not name the Pages URL".into());
        }
        for local in ["localhost", "127.0.0.1", "0.0.0.0", "file://", "[::1]"] {
            if text.contains(local) {
                return Err(format!("a result from a local server: `{local}`"));
            }
        }
        if !text.contains(&format!("{PAGES}coi-serviceworker.js")) {
            return Err("coi-serviceworker.js is not shown served from the site's origin".into());
        }
        let ts = tables(text);
        let chrome = ts
            .iter()
            .find(|t| !is_safari(t) && t.col("`crossOriginIsolated`").is_some())
            .ok_or("no Chrome isolation table")?;
        for col in [
            "`crossOriginIsolated`",
            "`SharedArrayBuffer`",
            "Wasm-threads probe",
        ] {
            let c = chrome
                .col(col)
                .ok_or(format!("Chrome's isolation table has no {col}"))?;
            if chrome.rows.iter().any(|r| r[c].is_empty()) {
                return Err(format!("a Chrome isolation row with no {col}"));
            }
        }
        for state in ["Active", "Unregistered"] {
            if !chrome.rows.iter().any(|r| r[0].starts_with(state)) {
                return Err(format!("Chrome has no `{state}` isolation row"));
            }
        }
        let safari = ts
            .iter()
            .find(|t| is_safari(t) && t.rows.iter().any(|r| r[0] == "Where egui ran"))
            .ok_or("no Safari isolation table")?;
        for state in ["Service worker active", "Unregistered, the same document"] {
            let row = safari
                .rows
                .iter()
                .find(|r| r[0].starts_with(state))
                .ok_or(format!("Safari has no `{state}` isolation row"))?;
            let all = row[1..].join(" ");
            let worker = &row[1];
            let isolated = worker.contains("crossOriginIsolated") || worker.contains("isolated");
            if !(isolated && all.contains("SharedArrayBuffer") && worker.contains("threads")) {
                return Err(format!(
                    "Safari's `{state}` row lacks isolation, SharedArrayBuffer or threads"
                ));
            }
        }
        Ok(())
    }

    #[test]
    fn isolation_on_pages() {
        check_isolation(&section()).unwrap();
    }

    negative_control!(
        isolation_on_pages,
        "the Never-registered reading said to come from a local server",
        expected = "a result from a local server",
        check_isolation(&edited(
            "in a fresh session.",
            "in a fresh session, on http://localhost:8000."
        ))
        .unwrap()
    );

    /// Each browser records the unregistered state.
    #[test]
    fn isolation_both_states() {
        check_isolation(&section()).unwrap();
    }

    negative_control!(
        isolation_both_states,
        "Safari's unregistered row dropped",
        expected = "Safari has no `Unregistered",
        check_isolation(&edited(
            "| Unregistered, the same document | `unregister()`",
            "| Re-read, the same document | `unregister()`"
        ))
        .unwrap()
    );

    /// The mock-app verify: the mock app with its "mock engine" tag; per browser and version, where egui ran, a worker on
    /// an OffscreenCanvas or the fallback, with how it was observed and, for a layout that did not run, what stopped it.
    fn check_where_ran(text: &str) -> Result<(), String> {
        if !text.contains("\"mock engine\" tag") {
            return Err("the mock engine tag is not reported".into());
        }
        let ts = tables(text);
        let chrome = ts
            .iter()
            .find(|t| t.col("Where egui ran").is_some())
            .ok_or("no Chrome where-egui-ran table")?;
        let (b, w, why, by) = (
            chrome.col("Browser, version").ok_or("no browser column")?,
            chrome.col("Where egui ran").unwrap(),
            chrome
                .col("Fallback reason")
                .ok_or("no fallback reason column")?,
            chrome.col("Observed by").ok_or("no observation column")?,
        );
        let mut layouts = Vec::new();
        for row in &chrome.rows {
            if !row[b].starts_with("Chrome ") || !row[b].chars().any(|c| c.is_ascii_digit()) {
                return Err(format!("a layout with no browser version: `{}`", row[b]));
            }
            if row[w].is_empty() || row[why].is_empty() || row[by].is_empty() {
                return Err("a layout with no observation".into());
            }
            layouts.push(row[1].clone());
        }
        for l in ["`?layout=worker`", "`?layout=main`"] {
            if !layouts.iter().any(|x| x == l) {
                return Err(format!("Chrome has no {l} row"));
            }
        }
        if !text.contains("*Safari ")
            || !text
                .split("*Safari ")
                .nth(1)
                .is_some_and(|s| s.starts_with(|c: char| c.is_ascii_digit()))
        {
            return Err("Safari's results carry no version".into());
        }
        let safari = ts
            .iter()
            .find(|t| is_safari(t) && t.rows.iter().any(|r| r[0] == "Where egui ran"))
            .ok_or("no Safari where-egui-ran row")?;
        let row = safari
            .rows
            .iter()
            .find(|r| r[0] == "Where egui ran")
            .unwrap();
        if !(row[1].contains("Web Worker on an OffscreenCanvas") || row[1].contains("fallback"))
            || !row[2].contains("main thread")
        {
            return Err("Safari's where-egui-ran row has no observation".into());
        }
        Ok(())
    }

    #[test]
    fn where_egui_ran() {
        check_where_ran(&section()).unwrap();
    }

    negative_control!(
        where_egui_ran,
        "a Chrome layout row with its version removed",
        expected = "no browser version",
        check_where_ran(&edited(
            "| Chrome 155.0.8059.85 | `?layout=main`",
            "| Chrome | `?layout=main`"
        ))
        .unwrap()
    );
}
