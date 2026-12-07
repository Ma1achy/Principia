//! The `gui` binary exits non-zero, saying why, on a command it does not run, on the mock (the `mock` feature) or on
//! the real engine; and the launch switch `PRIN_MOCK_INVALID` reaches the capture mode and the window. The switch test
//! sets process environment, so no other test in this binary may read it.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use gui::capture::{self, Step};
use gui::cli::mock::dispatch;
use gui::mock::canvas::MockCanvas;

/// The one scratch-path chooser, shared with `validation` (the GUI can't depend on it).
#[path = "../../validation/src/scratch_path.rs"]
mod scratch_path;

#[test]
fn binary_fails_on_a_command_it_does_not_run() {
    let out = Command::new(env!("CARGO_BIN_EXE_gui"))
        .arg("bogus")
        .output()
        .expect("gui ran");
    assert!(!out.status.success(), "`gui bogus` succeeded");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.starts_with("gui: "), "no reason given: {stderr}");
}

const VAR: &str = "PRIN_MOCK_INVALID";

/// The band left of the square.
const REGION: &str = "-0.5,-0.5,0,1.5";
const REGION_F: [f32; 4] = [-0.5, -0.5, 0.0, 1.5];

fn rejects(what: &str, check: impl FnOnce()) {
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(check));
    assert!(
        outcome.is_err(),
        "the check passed on {what}, which it must reject"
    );
}

fn out_dir(name: &str) -> PathBuf {
    let dir = scratch_path::unique(
        option_env!("CARGO_TARGET_TMPDIR"),
        format!("mock_invalid_at_launch/{name}"),
    );
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the output directory");
    dir
}

/// A runner for the window that must not be reached.
fn no_window(_: &str, _: eframe::NativeOptions, _: eframe::AppCreator<'static>) -> eframe::Result {
    panic!("the window opened")
}

/// Runs the capture mode with `steps` into `out`, the variable as `value` (`None`: unset).
fn capture_with(value: Option<&str>, steps: &str, out: &Path) -> Result<(), String> {
    match value {
        Some(v) => std::env::set_var(VAR, v),
        None => std::env::remove_var(VAR),
    }
    let args: Vec<String> = [
        "capture",
        "--screen",
        "01_main",
        "--steps",
        steps,
        "--out",
        out.to_str().expect("a UTF-8 path"),
    ]
    .map(str::to_owned)
    .to_vec();
    let result = dispatch(&args, no_window);
    std::env::remove_var(VAR);
    result
}

fn read_png(path: &Path) -> Vec<u8> {
    let file = std::fs::File::open(path).expect("the capture");
    let mut reader = png::Decoder::new(std::io::BufReader::new(file))
        .read_info()
        .expect("a PNG");
    let mut rgba = vec![0; reader.output_buffer_size().expect("a size")];
    reader.next_frame(&mut rgba).expect("its pixels");
    rgba
}

/// A refusal of `value`: an error whose message names the value.
fn check_refused(value: &str, result: &Result<(), String>) {
    let message = result
        .as_ref()
        .err()
        .unwrap_or_else(|| panic!("{VAR}={value:?} accepted"));
    assert!(
        message.contains(value),
        "the refusal of {value:?} does not name it: {message}"
    );
}

#[test]
fn mock_invalid_at_launch() {
    let steps = "f3";
    let canvas = Arc::new(MockCanvas::new().expect("a GPU adapter for the mock's canvas"));
    // What flag_invalid draws, F3 off, and the unflagged capture.
    canvas.flag_invalid(REGION_F);
    let flagged = capture::shoot(canvas.clone(), &[Step::F3]).rgba;
    canvas.flag_invalid([0.0; 4]);
    let plain = capture::shoot(canvas.clone(), &[Step::F3]).rgba;
    assert!(flagged != plain, "the region changes nothing F3 off");
    drop(canvas);

    // Set at launch, the capture mode draws what flag_invalid draws.
    let out = out_dir("set");
    capture_with(Some(REGION), steps, &out).expect("the capture with the region");
    let set = read_png(&out.join("capture.png"));
    let check = |rgba: &[u8]| assert!(rgba == flagged, "the capture is not the flagged one");
    check(&set);
    // Control: unset, the capture is the unflagged one, which the check rejects.
    let out = out_dir("unset");
    capture_with(None, steps, &out).expect("the capture with no region");
    let unset = read_png(&out.join("capture.png"));
    assert!(unset == plain, "unset, the capture is not the plain one");
    rejects("the capture with the variable unset", || check(&unset));

    // A malformed value is refused, naming it, by the capture mode and by the window, which never opens.
    for bad in ["abc", "0,0,1", "0,0,1,1,1", "0;0;1;1", "-0.5,-0.5,0,x"] {
        let out = out_dir("bad");
        let result = capture_with(Some(bad), steps, &out);
        check_refused(bad, &result);
        assert!(
            !out.join("capture.png").exists(),
            "a capture written for {bad:?}"
        );
        std::env::set_var(VAR, bad);
        let window = dispatch(&[], no_window);
        std::env::remove_var(VAR);
        check_refused(bad, &window);
    }
    rejects("a well-formed value read as refused", || {
        check_refused(REGION, &Ok(()))
    });
    rejects("a refusal that does not name the value", || {
        check_refused("abc", &Err(format!("{VAR} is malformed")))
    });
}
