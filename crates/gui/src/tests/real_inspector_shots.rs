//! The screenshots of the pinned trajectory's CPU / GPU line in the Trajectory panel, and of the Inspector's Create &
//! locate placement and its Precision section, on the real engine, its
//! field a small one computed first on the CPU so a machine without the GPU kernel takes them in minutes.
//!
//! It writes pictures and judges nothing, so it is ignored by default: `PRIN_SHOT_DIR=<dir> cargo test --release -p gui
//! --lib real_inspector_shots -- --ignored`.

use std::path::Path;

use engine::field::Cpu;

use crate::app::App;
use crate::capture::{
    inspector_case, render_frame_on, write, InspectorCase, FORMAT, PIXELS_PER_POINT, SIZE,
};
use crate::cli::real::open_capture;
use crate::headless::Headless;

/// The field's samples a side.
const SAMPLES: usize = 128;

#[test]
#[ignore = "writes screenshots under PRIN_SHOT_DIR"]
fn real_inspector_shots() {
    let dir = std::env::var_os("PRIN_SHOT_DIR").expect("PRIN_SHOT_DIR names the directory");
    let (side, canvas) = open_capture(&Cpu, [SAMPLES; 2], None).expect("the real side");
    let mut app = App::new(side, FORMAT);
    let mut h = Headless::new(SIZE, PIXELS_PER_POINT);
    for _ in 0..4 {
        let _ = h.frame(&mut app, Vec::new());
    }
    app.pin_at([0.4, 0.6]);
    let asked = std::time::Instant::now();
    while app.trajectory.precision.is_none() && asked.elapsed().as_secs() < 300 {
        let _ = h.frame(&mut app, Vec::new());
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(
        app.trajectory.precision.is_some(),
        "the pin's comparison never came"
    );
    let _ = render_frame_on(canvas.as_ref(), &mut app, &mut h);
    canvas.wait();
    let shot = render_frame_on(canvas.as_ref(), &mut app, &mut h);
    write(&shot, &Path::new(&dir).join("trajectory_pinned_precision")).expect("written");
    app.trajectory.pin = None;
    for (name, case) in [
        ("inspector_placement", InspectorCase::Placement),
        ("inspector_precision", InspectorCase::Precision),
    ] {
        inspector_case(&mut app, &mut h, [0.4, 0.6], case);
        for _ in 0..8 {
            let _ = h.frame(&mut app, Vec::new());
        }
        let _ = render_frame_on(canvas.as_ref(), &mut app, &mut h);
        canvas.wait();
        let shot = render_frame_on(canvas.as_ref(), &mut app, &mut h);
        write(&shot, &Path::new(&dir).join(name)).expect("written");
    }
}
