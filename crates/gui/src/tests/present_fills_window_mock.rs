//! `present_fills_window_mock` (REQ-GUI-179; R-406, R-407; render_gui_spec § "Export & share"): present mode, opened
//! from Export & share by the keys, hides the chrome as F3 does, so its figure fills the window the same way: its
//! capture equals the F3-off one, and Esc restores the shown capture pixel for pixel. Present sends no `SetField`.
//! Each check also runs on an input it must reject (R-176, through `rejects`). These run on the GPU, on
//! `PRIN_GPU_BACKEND`'s backend (R-206).

use eframe::egui::{Key, Modifiers};

use super::f3_fills_window_mock::{canvas, check_covers, left_in, shown_px};
use super::support::{focus, headless, mock_app, press, rejects};
use crate::app::App;
use crate::capture::{shoot, Step};
use crate::headless::Headless;
use crate::side::MockSide;
use crate::windows::export;

/// The keys to Export & share's Present, focused, not yet pressed: Tab to the top bar, Enter into it, → six times to
/// Export…, Enter to open the window, then Tab three times, past File, Image and State, to its Present section. The
/// screenshot case `mock_present` plays these and Enter.
const TO_PRESENT: [(Key, Step); 12] = [
    (Key::Tab, Step::Tab),
    (Key::Enter, Step::Enter),
    (Key::ArrowRight, Step::ArrowRight),
    (Key::ArrowRight, Step::ArrowRight),
    (Key::ArrowRight, Step::ArrowRight),
    (Key::ArrowRight, Step::ArrowRight),
    (Key::ArrowRight, Step::ArrowRight),
    (Key::ArrowRight, Step::ArrowRight),
    (Key::Enter, Step::Enter),
    (Key::Tab, Step::Tab),
    (Key::Tab, Step::Tab),
    (Key::Tab, Step::Tab),
];

/// [`TO_PRESENT`]'s steps, then `more`.
fn steps(more: &[Step]) -> Vec<Step> {
    TO_PRESENT
        .iter()
        .map(|(_, s)| *s)
        .chain(more.iter().copied())
        .collect()
}

/// The screenshot case `01_main/mock_present` plays [`TO_PRESENT`] and Enter.
#[test]
fn present_fills_window_mock_case_plays_the_route() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/screenshot/01_main/cases.json"
    );
    let cases: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).expect("01_main's cases"))
            .expect("JSON");
    let case = cases["cases"]
        .as_array()
        .expect("a list")
        .iter()
        .find(|c| c["name"] == "mock_present")
        .expect("a mock_present case");
    let names: Vec<&str> = case["surface"]["steps"]
        .as_array()
        .expect("steps")
        .iter()
        .map(|s| s.as_str().expect("a step name"))
        .collect();
    let parsed: Vec<Step> = names
        .iter()
        .map(|n| Step::parse(n).expect("a step"))
        .collect();
    assert_eq!(parsed, steps(&[Step::Enter]));
    rejects("the route without its Enter", || {
        assert_eq!(parsed, steps(&[]))
    });
}

#[test]
fn present_fills_window_mock_as_f3_off() {
    let canvas = canvas();
    let f3_off = shoot(canvas.clone(), &[Step::F3]);
    let before = shoot(canvas.clone(), &steps(&[]));
    let present = shoot(canvas.clone(), &steps(&[Step::Enter]));
    let back = shoot(canvas, &steps(&[Step::Enter, Step::Escape]));
    check_covers(&present.rgba, "present mode");
    assert!(
        present.rgba == f3_off.rgba,
        "present mode is not the F3-off capture"
    );
    assert!(present.names.is_empty(), "chrome named in present mode");
    assert!(
        back.rgba == before.rgba,
        "Esc did not restore the shown capture"
    );
    // A present mode left in the shown rect fails the coverage check.
    rejects("a present mode left in the shown rect", || {
        check_covers(&left_in(&present.rgba, shown_px()), "left in its rect")
    });
    rejects("the shown capture taken as present mode", || {
        assert!(before.rgba == f3_off.rgba, "the shown capture")
    });
}

/// Frames enough for a snapshot to be read after an edit.
fn settle(h: &mut Headless, app: &mut App<MockSide>) {
    for _ in 0..3 {
        let _ = h.frame(app, Vec::new());
    }
}

/// The undo depth, the `SetField`s the mock logged and the chart.
fn logged(app: &App<MockSide>) -> (u32, usize, engine::contract::sim_config::Plane) {
    let n = app
        .console()
        .iter()
        .filter(|e| e.message.starts_with("SetField"))
        .count();
    (
        app.snapshot().history.undo_depth,
        n,
        app.snapshot().sim.plane.clone(),
    )
}

#[test]
fn present_fills_window_mock_sends_no_set_field() {
    let mut app = mock_app();
    let mut h = headless();
    settle(&mut h, &mut app);
    for (key, _) in TO_PRESENT {
        press(&mut h, &mut app, key, Modifiers::NONE);
    }
    settle(&mut h, &mut app);
    assert_eq!(
        focus(&app).last(),
        Some(&export::PRESENT),
        "the route ends on Present"
    );
    let before = logged(&app);
    press(&mut h, &mut app, Key::Enter, Modifiers::NONE);
    settle(&mut h, &mut app);
    assert!(app.present, "Enter on Present entered present mode");
    assert_eq!(logged(&app), before, "present mode sent an edit");
    press(&mut h, &mut app, Key::Escape, Modifiers::NONE);
    settle(&mut h, &mut app);
    assert!(!app.present, "Esc left present mode");
    assert_eq!(logged(&app), before, "Esc sent an edit");
    rejects("an undo depth one deeper", || {
        let (depth, n, plane) = logged(&app);
        assert_eq!((depth + 1, n, plane), before)
    });
}

mod dx12_canvas {
    use crate::mock::canvas::{backend, BACKEND_VAR};

    /// Whether this test build has gui's `dx12` feature, read by the test crate itself.
    const FEATURE: bool = cfg!(feature = "dx12");

    /// `check` must panic: the control that shows the check can fail.
    fn rejects(what: &str, check: impl FnOnce()) {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(check));
        assert!(outcome.is_err(), "control passed: {what}");
    }

    /// The selection `backend` makes, as a function of the variable's value.
    type Choice<'a> = &'a dyn Fn(Option<&str>) -> Result<wgpu::Backends, String>;

    /// `PRIN_GPU_BACKEND=dx12` as `choice` takes it in a build with the feature (`feature`) or without: with it, DX12 and
    /// only DX12; without it, refused naming the variable and, once the variable's own setting is taken out, the feature.
    /// Unset is the platform's backend, never DX12, either way.
    fn check(choice: Choice, feature: bool) {
        match (feature, choice(Some("dx12"))) {
            (true, got) => assert_eq!(
                got,
                Ok(wgpu::Backends::DX12),
                "dx12 with the feature did not select DX12"
            ),
            (false, Ok(b)) => panic!("dx12 without the feature was accepted, as {b:?}"),
            (false, Err(err)) => {
                assert!(
                    err.contains(BACKEND_VAR),
                    "the refusal names no variable: {err}"
                );
                let mut rest = err.clone();
                for setting in ["=\"dx12\"", "='dx12'", "=dx12"] {
                    rest = rest.replace(&format!("{BACKEND_VAR}{setting}"), BACKEND_VAR);
                }
                let rest = rest.to_lowercase();
                assert!(
                    rest.contains("feature") && rest.contains("dx12"),
                    "the refusal does not name the feature `dx12`: {err}"
                );
            }
        }
        let platform = if cfg!(target_os = "macos") {
            wgpu::Backends::METAL
        } else {
            wgpu::Backends::VULKAN
        };
        assert_eq!(
            choice(None),
            Ok(platform),
            "unset is not the platform's backend"
        );
    }

    #[test]
    fn mock_canvas_reads_dx12_as_this_build() {
        check(&backend, FEATURE);
        rejects("this build read as the other one", || {
            check(&backend, !FEATURE)
        });
        rejects("a refusal naming the variable and no feature", || {
            check(
                &|v| match v {
                    Some("dx12") => backend(Some("gl")).map(|_| wgpu::Backends::DX12),
                    v => backend(v),
                },
                false,
            )
        });
        rejects("unset selecting DX12", || {
            check(
                &|v| match v {
                    None => Ok(wgpu::Backends::DX12),
                    v => backend(v),
                },
                FEATURE,
            )
        });
    }
}
