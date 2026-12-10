//! The free-fall plane's event-class picture: the preset at equal masses over its window, every start released from rest,
//! coloured by how it ends (the outcome palette of the live field: escape, bounded, the three collision pairs).
//!
//! `free_fall_render [N [BANDS [OUTDIR]]]` renders `N × N` samples (default 1024) and writes `free_fall_plane_events.png` and
//! `free_fall_plane_events.txt` (the outcome histogram) into `OUTDIR` (default `docs/screenshots/free_fall_plane`). The field
//! is the CPU backend's own march, the one the app shows at 64 × 64, so a sample's class is what the app's field holds there.
//!
//! The field is computed in `BANDS` horizontal bands (default 16), each a field of its own over that band's rows of the
//! window, so a long run reports its progress. A band is a window of the same width and `1/BANDS` of the height whose
//! sample centres are the full field's, so the bands put together are the whole field; `free_fall_render check` renders
//! 64 × 64 whole and in 4 bands and fails unless the two are equal.

use std::time::Instant;

use engine::contract::sim_config::Window;
use engine::field::{Cpu, Field, FieldBackend};
use engine::outcome_presets::Preset;
use kernel::payload::{
    STATE_BOUNDED, STATE_COLLISION, STATE_DECODE_FAILED, STATE_ESCAPE, STATE_RUNNING,
    STATE_SIM_FAILED,
};

/// The field of the free-fall preset at `n × n` samples, in `bands` bands from the bottom.
fn render(n: usize, bands: usize, report: bool) -> Field {
    assert!(
        bands > 0 && n.is_multiple_of(bands),
        "{bands} bands do not divide {n} rows"
    );
    let base = Preset::FreeFall.sim();
    let whole = base.chart.window;
    let mut outcomes = Vec::with_capacity(n * n);
    let start = Instant::now();
    for band in 0..bands {
        let mut sim = base.clone();
        let half = whole.half[1] / bands as f64;
        sim.chart.window = Window {
            centre: [
                whole.centre[0],
                whole.centre[1] + whole.half[1] * (2.0 * (band as f64 + 0.5) / bands as f64 - 1.0),
            ],
            half: [whole.half[0], half],
        };
        let field = Cpu.field(&sim, [n, n / bands]).expect("the band's field");
        outcomes.extend(field.outcomes);
        if report {
            println!(
                "band {} of {bands} done at {:.0} s",
                band + 1,
                start.elapsed().as_secs_f64()
            );
        }
    }
    Field {
        size: [n, n],
        outcomes,
    }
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

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("check") {
        let whole = Cpu
            .field(&Preset::FreeFall.sim(), [64, 64])
            .expect("the whole field");
        let banded = render(64, 4, false);
        assert_eq!(
            whole.outcomes, banded.outcomes,
            "the bands are not the whole field"
        );
        println!("64 x 64: the four bands equal the whole field");
        return;
    }
    let n: usize = args.first().map_or(1024, |a| a.parse().expect("N"));
    let bands: usize = args.get(1).map_or(16, |a| a.parse().expect("BANDS"));
    let out = args
        .get(2)
        .map_or("docs/screenshots/free_fall_plane", String::as_str);
    let field = render(n, bands, true);
    std::fs::create_dir_all(out).expect("the output directory");
    let file = std::fs::File::create(format!("{out}/free_fall_plane_events.png")).expect("the PNG");
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), n as u32, n as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_compression(png::Compression::High);
    enc.write_header()
        .expect("the PNG's header")
        .write_image_data(&field.rgba8())
        .expect("the PNG's rows");
    let mut text = format!(
        "# Free-fall plane at equal masses, window +-1.5, {n} x {n} samples: outcome histogram. To regenerate: \
         cargo run --release -p engine --example free_fall_render\n# state detail samples\n"
    );
    for (o, count) in field.histogram() {
        text += &format!("{} {} {count}\n", state_name(o.state), o.detail);
    }
    text += &format!("total {}\n", field.outcomes.len());
    std::fs::write(format!("{out}/free_fall_plane_events.txt"), text).expect("the histogram");
}
