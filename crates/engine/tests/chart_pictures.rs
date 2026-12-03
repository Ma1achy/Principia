//! A golden picture per registered chart: the image the chart shows at its default window, 16 × 16 samples at horizon 3
//! on the CPU, compared with `tests/chart_pictures/<chart>.png` (`Field::rgba8`) and `<chart>.txt` (its outcome
//! histogram). It guards what a chart shows, so a change to how charts are registered, viewed, tilted or saved that
//! moves a picture fails here and is not left to be seen by eye.
//!
//! **The charts** are `kernel::chart::REGISTRY`'s, each built as `path_support::each_chart` builds it, over the window
//! the chart switch shows it in (`Window::SQUARE` where the chart's coordinates run 0 to 1). `BodyPlane`, `ThirdBody`
//! and `FixedK` are outside the registry and are not here.
//!
//! **The render** is the field's own march without its latent plane: the chart's f64 decode at the sample's chart
//! point (`Window::at` of the sample centre `((x + ½)/w, (y + ½)/h)`), narrowed once to f32, marched by
//! `engine::field::outcome` over `boundaries(horizon)` sync boundaries. Each sample is independent of the others and of
//! the thread count.
//!
//! **The criterion**, written before the first run: each chart's stored histogram and image are the computed ones, every
//! line and every pixel, if the difference measured between a debug and a release build on the same machine is zero;
//! otherwise the count of differing pixels may be at most the largest measured. **Measured**: the files were written by
//! a debug build and a release build computed every chart's picture again, 0 of 256 pixels differing on each of the 11
//! charts and every histogram equal, so the criterion is exact. The CPU path has no platform-dependent arithmetic (the
//! chart's f64 decode uses the kernel's pinned libm and is narrowed once; the f32 march uses only correctly rounded
//! IEEE operations), so a difference is a change in what a chart shows: do not loosen this to pass.
//!
//! **On a failure** the test says how many pixels differ and where the first is, and writes the picture it computed to
//! `target/tmp/chart_pictures/` to be looked at beside the stored one.
//!
//! **To regenerate on purpose** (a chart's physics or colours were meant to change):
//! `PRINCIPIA_BLESS_CHART_PICTURES=1 cargo test -p engine --test chart_pictures`, then look at the images' diff and
//! commit the files. Nothing rewrites them otherwise.

mod path_support;

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use engine::contract::sim_config::Window;
use engine::field::{boundaries, heggie_params, outcome, Field, Outcome};
use engine::first_slice::{narrow, uniforms};
use engine::lookup::Fill;
use kernel::generated::links::Defaults;
use kernel::payload::{
    STATE_BOUNDED, STATE_COLLISION, STATE_DECODE_FAILED, STATE_ESCAPE, STATE_RUNNING,
    STATE_SIM_FAILED,
};
use path_support::{each_chart, Visit};
use validation::negative_control;

/// The variable that, set, makes the test rewrite the stored files from the pictures it computes.
const BLESS: &str = "PRINCIPIA_BLESS_CHART_PICTURES";

/// The picture's samples across and up.
const SIZE: [usize; 2] = [16, 16];

/// The horizon: the golden frame's, short enough for a debug build to march every chart in seconds.
const HORIZON: f64 = 3.0;

/// The field of `chart` over `window` at the horizon `t`.
fn picture<C>(chart: &C, window: Window, t: f64) -> Field
where
    C: Fill,
    f64: From<C::Param>,
{
    let key = uniforms(t).expect("the march key");
    let params = heggie_params();
    let k_target = boundaries(t, &params);
    let [w, h] = SIZE;
    let mut outcomes = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let s = (x as f64 + 0.5) / w as f64;
            let v = (y as f64 + 0.5) / h as f64;
            let [cu, cv] = window.at(s, v);
            let d = chart.decode_at::<Defaults, f64>(cu, cv);
            let o = outcome(&narrow(&d.ic), d.degenerate, key.radius, k_target, &params);
            outcomes.push(Outcome {
                state: o.state,
                detail: o.detail,
            });
        }
    }
    Field {
        size: SIZE,
        outcomes,
    }
}

/// Each chart's picture at the horizon `t`, in registry order.
struct Pictures {
    t: f64,
    out: Vec<(&'static str, Field)>,
}

impl Visit for Pictures {
    fn chart<C>(&mut self, name: &'static str, chart: C, window: Window)
    where
        C: Fill + 'static,
        f64: From<C::Param>,
    {
        self.out.push((name, picture(&chart, window, self.t)));
    }
}

fn pictures(t: f64) -> Vec<(&'static str, Field)> {
    let mut p = Pictures { t, out: Vec::new() };
    each_chart(&mut p);
    p.out
}

fn golden_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/chart_pictures")
}

fn state_name(state: u32) -> &'static str {
    match state {
        STATE_ESCAPE => "escape",
        STATE_BOUNDED => "bounded",
        STATE_COLLISION => "collision",
        STATE_RUNNING => "running",
        STATE_SIM_FAILED => "sim_failed",
        STATE_DECODE_FAILED => "decode_failed",
        _ => "unknown",
    }
}

/// `field`'s histogram as the stored text: a line per `(state, detail)` in order, then the total.
fn histogram_text(name: &str, field: &Field) -> String {
    let [w, h] = field.size;
    let mut text = format!(
        "# {name}: outcome histogram of {w} x {h} samples. To regenerate: crates/engine/tests/chart_pictures.rs.\n\
         # state detail samples\n"
    );
    for (o, n) in field.histogram() {
        let _ = writeln!(text, "{} {} {n}", state_name(o.state), o.detail);
    }
    let _ = writeln!(text, "total {}", field.outcomes.len());
    text
}

fn png_bytes(rgba: &[u8], [w, h]: [usize; 2]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, w as u32, h as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::High);
    let mut writer = encoder.write_header().expect("the PNG's header");
    writer.write_image_data(rgba).expect("the PNG's rows");
    writer.finish().expect("the PNG's end");
    out
}

/// The PNG at `path` as 8-bit RGBA texels from the top row, and its `[w, h]`.
fn read_png(path: &Path) -> (Vec<u8>, [usize; 2]) {
    let file = std::fs::File::open(path)
        .unwrap_or_else(|e| panic!("{}: {e}: to create it, set {BLESS}=1", path.display()));
    let mut reader = png::Decoder::new(std::io::BufReader::new(file))
        .read_info()
        .expect("the stored PNG's header");
    let info = reader.info();
    assert_eq!(
        (info.color_type, info.bit_depth),
        (png::ColorType::Rgba, png::BitDepth::Eight),
        "the stored image is not 8-bit RGBA"
    );
    let size = [info.width as usize, info.height as usize];
    let mut rgba = vec![0; size[0] * size[1] * 4];
    reader.next_frame(&mut rgba).expect("the stored PNG's rows");
    (rgba, size)
}

fn write(name: &str, field: &Field, dir: &Path) {
    std::fs::create_dir_all(dir).expect("the pictures' directory");
    std::fs::write(
        dir.join(format!("{name}.png")),
        png_bytes(&field.rgba8(), field.size),
    )
    .expect("the image");
    std::fs::write(dir.join(format!("{name}.txt")), histogram_text(name, field))
        .expect("the histogram");
}

/// Asserts that `field` is the stored picture of `name` (the module's criterion): its histogram the stored one, line for
/// line, and its image the stored one, pixel for pixel.
fn check(name: &str, field: &Field) {
    let dir = golden_dir();
    let stored_text =
        std::fs::read_to_string(dir.join(format!("{name}.txt"))).unwrap_or_else(|e| {
            panic!("{name}: the stored histogram: {e}: to create it, set {BLESS}=1")
        });
    let text = histogram_text(name, field);
    let histogram_matches = text.lines().eq(stored_text.lines());
    let (stored, stored_size) = read_png(&dir.join(format!("{name}.png")));
    let rgba = field.rgba8();
    let differing: Vec<usize> = if stored_size == field.size {
        (0..rgba.len() / 4)
            .filter(|i| rgba[i * 4..i * 4 + 4] != stored[i * 4..i * 4 + 4])
            .collect()
    } else {
        Vec::new()
    };
    if histogram_matches && stored_size == field.size && differing.is_empty() {
        return;
    }

    let out = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("chart_pictures");
    write(name, field, &out);
    let mut report = format!("{name}: the picture is not the stored one.\n");
    if histogram_matches {
        report += "its histogram is the stored one\n";
    } else {
        let _ = write!(
            report,
            "its histogram is not the stored one.\nstored:\n{stored_text}computed:\n{text}"
        );
    }
    if stored_size != field.size {
        let _ = writeln!(
            report,
            "the stored image is {stored_size:?}, the picture {:?}",
            field.size
        );
    } else if let Some(&first) = differing.first() {
        let _ = writeln!(
            report,
            "{} of {} pixels differ, the first at column {}, row {} from the top: stored {:?}, computed {:?}",
            differing.len(),
            rgba.len() / 4,
            first % field.size[0],
            first / field.size[0],
            &stored[first * 4..first * 4 + 4],
            &rgba[first * 4..first * 4 + 4]
        );
    } else {
        report += "its image is the stored one\n";
    }
    panic!(
        "{report}the computed picture is {name}.png in {}",
        out.display()
    );
}

#[test]
fn every_registered_chart_shows_its_stored_picture() {
    let all = pictures(HORIZON);
    if std::env::var_os(BLESS).is_some() {
        for (name, field) in &all {
            write(name, field, &golden_dir());
        }
    }
    let names: Vec<&str> = all.iter().map(|(n, _)| *n).collect();
    assert_eq!(
        names,
        [
            "Latent",
            "ShapeSphere",
            "Burrau",
            "EuclidPlane",
            "BurrauThetaK",
            "BurrauThetaLz",
            "BurrauThetaDeltaM",
            "InvariantLE",
            "InvariantLK",
            "MassSimplex",
            "Mixed"
        ],
        "the charts the pictures cover"
    );
    for (name, field) in &all {
        check(name, field);
    }
}

#[test]
fn every_chart_has_a_picture_with_more_than_one_outcome() {
    for (name, field) in pictures(HORIZON) {
        assert!(
            field.histogram().len() > 1,
            "{name}: one outcome everywhere, so its golden cannot tell a change from none"
        );
    }
}

negative_control!(
    every_registered_chart_shows_its_stored_picture,
    "each chart's picture at half the horizon, and each chart's own picture with its rows reversed, which keeps the \
     histogram and so can only be caught by the image: each must fail its chart's check",
    expected = "the picture is not the stored one",
    {
        let mut wrong = 0;
        for (name, field) in &pictures(HORIZON / 2.0) {
            wrong += usize::from(std::panic::catch_unwind(|| check(name, field)).is_err());
        }
        assert!(wrong > 0, "no chart's picture changed at half the horizon");
        let mut mirrored = 0;
        let golden = pictures(HORIZON);
        for (name, field) in &golden {
            let flipped = rows_reversed(field);
            if flipped != *field {
                mirrored += 1;
                assert!(
                    std::panic::catch_unwind(|| check(name, &flipped)).is_err(),
                    "{name}: the picture with its rows reversed passed"
                );
            }
        }
        assert!(mirrored > 0, "every picture is its own mirror image");
        let (name, field) = &golden[0];
        check(name, &rows_reversed(field))
    }
);

/// `field` with its rows in the opposite order, top for bottom.
#[cfg(feature = "controls")]
fn rows_reversed(field: &Field) -> Field {
    Field {
        size: field.size,
        outcomes: field
            .outcomes
            .chunks(field.size[0])
            .rev()
            .flatten()
            .copied()
            .collect(),
    }
}
