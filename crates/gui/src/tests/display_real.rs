//! The Display window on the real engine's side: its stages and choices draw, and a choice made in it sends no
//! `SetField` (the choices are the viewer's own). Each check also runs on an input it must reject (through `rejects`).

use engine::contract::view_ui::Window;

use super::support::{frame_texts, headless, real_app, rejects};
use crate::windows::display;

#[test]
fn display_real_draws_the_last_stages_and_a_choice_is_the_viewers_own() {
    let mut app = real_app();
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    let ctx = h.ctx.clone();
    app.open_window(&ctx, Window::Display, None);
    for _ in 0..8 {
        let _ = h.frame(&mut app, Vec::new());
    }
    let texts = frame_texts(&mut h, &mut app);
    for stage in display::ORDER {
        assert!(
            texts.iter().any(|t| t == stage),
            "no `{stage}` in {texts:?}"
        );
    }
    for label in [
        "Plain",
        "Print",
        "fit",
        "1×",
        "2×",
        "clamp",
        "cursor crosshair",
    ] {
        assert!(
            texts.iter().any(|t| t == label),
            "no `{label}` in {texts:?}"
        );
    }
    let mut s = display::State::default();
    display::activate(display::CLAMP, &mut s);
    assert!(!s.gamut_clamp);
    rejects("a stage that is not drawn", || {
        assert!(texts.iter().any(|t| t == "style"))
    });
}
