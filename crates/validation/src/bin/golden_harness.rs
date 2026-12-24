//! The golden harness's scene renderer, which `cargo xtask golden` runs for a case of the harness kind: xtask reaches
//! `validation` only as a dev-dependency (systems_architecture §7.1; R-176, R-187), so it runs this binary, as it runs
//! `gate` (TASK-M1-09; RQ-229).
//!
//! `golden_harness --scene <name>`: renders the synthetic scene `name` (`validation::golden_scene`, a structural
//! scene, `validation::structural_scene`, a shape-sphere scene, `validation::shape_scene`, a DECODE preset scene,
//! `validation::decode_preset::golden`, a ROUNDTRIP preset scene, `validation::roundtrip_preset::golden`, or a Chazy
//! energy scene, `validation::chazy_scene`) on the backend `PRIN_GPU_BACKEND` names into an `Rgba32Float` target and
//! writes the float image (`golden_scene::MAGIC`'s format) to stdout. `golden_harness --list` prints the scenes,
//! `m1-numeric`'s, then `debug-views`'s, then the structural ones, then the shape sphere's, then the debug checks'
//! (`validation::check_scene`), then the DECODE preset's,
//! then the ROUNDTRIP preset's, then the Chazy energy scenes.

use std::io::Write as _;
use std::process::ExitCode;

use validation::{
    chazy_scene, check_scene, decode_preset, golden_scene, roundtrip_preset, shape_scene,
    structural_scene,
};

/// A scene of either kind.
enum Scene {
    Field(golden_scene::Scene),
    Structural(structural_scene::StructuralScene),
    Decode(decode_preset::Scene),
    RoundTrip(decode_preset::Scene),
    Chazy(chazy_scene::Scene),
}

fn run(args: &[&str]) -> Result<(), String> {
    match args {
        ["--list"] => {
            for name in golden_scene::NAMES {
                println!("{name}");
            }
            for case in golden_scene::debug_cases()? {
                println!("{}", case.name);
            }
            for name in structural_scene::NAMES {
                println!("{name}");
            }
            for name in shape_scene::NAMES {
                println!("{name}");
            }
            for name in check_scene::NAMES {
                println!("{name}");
            }
            for chart in render::presets::DecodeChart::ALL {
                println!("{}", decode_preset::golden_name(chart));
            }
            for chart in roundtrip_preset::CHARTS {
                println!("{}", roundtrip_preset::golden_name(chart));
            }
            for name in chazy_scene::NAMES {
                println!("{name}");
            }
            Ok(())
        }
        ["--scene", name] => {
            // The scene is looked up before the device is opened, so an unknown name fails naming the scenes.
            let scene = if structural_scene::NAMES.contains(name) {
                Scene::Structural(structural_scene::scene(name)?)
            } else if shape_scene::NAMES.contains(name) {
                Scene::Field(shape_scene::scene(name)?.scene)
            } else if check_scene::NAMES.contains(name) {
                Scene::Field(check_scene::scene(name)?)
            } else if let Some(chart) = decode_preset::golden_chart(name) {
                Scene::Decode(decode_preset::golden(chart)?)
            } else if let Some(chart) = roundtrip_preset::golden_chart(name) {
                Scene::RoundTrip(roundtrip_preset::golden(chart)?)
            } else if chazy_scene::NAMES.contains(name) {
                Scene::Chazy(chazy_scene::scene(name)?)
            } else {
                Scene::Field(golden_scene::scene(name)?)
            };
            let gpu = validation::gpu::GpuHarness::new().map_err(|e| e.to_string())?;
            let ((width, height), pixels) = match scene {
                Scene::Field(s) => (s.size(), s.render(gpu.device(), gpu.queue())?),
                Scene::Structural(s) => (s.size(), s.render(gpu.device(), gpu.queue())?),
                Scene::Decode(s) => (s.size(), s.render(gpu.device(), gpu.queue())?),
                Scene::Chazy(s) => (s.size(), s.render(gpu.device(), gpu.queue())?),
                Scene::RoundTrip(s) => (
                    s.size(),
                    roundtrip_preset::render(&s, gpu.device(), gpu.queue())?,
                ),
            };
            let mut stdout = std::io::stdout().lock();
            stdout
                .write_all(&golden_scene::encode_image(width, height, &pixels))
                .and_then(|()| stdout.flush())
                .map_err(|e| format!("cannot write the image to stdout: {e}"))
        }
        _ => Err(format!(
            "unrecognised arguments `{}`; usage: golden_harness (--scene <name> | --list)",
            args.join(" ")
        )),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("golden_harness: {message}");
            ExitCode::FAILURE
        }
    }
}
