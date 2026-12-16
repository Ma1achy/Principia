//! The Chart builder's 1D option and its strip (design § 10.1): the dimension control, the strip render on the real
//! engine's CPU march, the line's geometry, and the saved preset. Each check is also run on an input it must reject,
//! through [`rejects`].
//!
//! **The criteria, written before the first run.**
//! - *The option.* The dimension control steps 2D → 1D along horizontal → 1D along vertical → 2D; a 1D draft's labels
//!   carry `1-swept family`, its built chart is `1 + 7`, and Apply sends nothing.
//! - *The strip.* A 1D draft along the horizontal renders exactly one row of samples along that axis, each a march, none
//!   blank on the latent chart; along the vertical, one column. A 2D render is not a strip.
//! - *The line.* Sample `i` of `n` sits at `(i + ½)/n` along the swept axis; the largest value reaches the far side, a
//!   zero value the near side; a forbidden sample splits the line.
//! - *The preset.* A saved 1D preset reads back with its annotation axis.

use eframe::egui::{self, pos2, Rect};
use engine::chart_preview::{self, ChartAxis};
use engine::contract::sim_config::Plane;
use engine::first_slice::Outcome;

use super::support::rejects;
use crate::windows::chart_builder::{self, composition, quick_render, strip, Draft};

fn one_d(annotation: ChartAxis) -> Draft {
    let mut d = Draft::default();
    d.composition.annotation = Some(annotation);
    d
}

fn check_option(steps: usize) {
    let mut d = Draft::default();
    let mut edits = Vec::new();
    let plane: Plane = d.plane();
    let mut seen = vec![composition::dimension_name(d.composition.annotation)];
    for _ in 0..steps {
        chart_builder::activate(composition::DIMENSION, &mut d, &plane, &mut edits);
        seen.push(composition::dimension_name(d.composition.annotation));
    }
    assert_eq!(
        seen,
        ["2D", "1D along horizontal", "1D along vertical", "2D"],
        "the dimension steps"
    );
}

fn check_one_d_draft(d: &Draft) {
    let engine = d.engine();
    let labels = chart_preview::explain(&engine).expect("not refused");
    assert!(
        labels.iter().any(|l| l == "1-swept family"),
        "labelled {labels:?}"
    );
    let family = chart_preview::build(&engine, false)
        .and_then(|b| b.family())
        .expect("well-posed");
    assert_eq!((family.swept, family.frozen), (1, 7), "1 + 7");
    assert!(d.applied().is_err(), "Apply sends a 1D chart as a plane");
}

#[test]
fn one_d_chart_builder_option() {
    check_option(3);
    rejects("a control that steps twice", || check_option(2));
    for a in [ChartAxis::Horizontal, ChartAxis::Vertical] {
        check_one_d_draft(&one_d(a));
    }
    rejects("the 2D draft", || check_one_d_draft(&Draft::default()));
}

/// The cells the quick render finishes for `draft` at `size`, waited for.
fn rendered(draft: &Draft, size: [usize; 2]) -> Vec<Option<Outcome>> {
    let ctx = egui::Context::default();
    let mut job = quick_render::Job::default();
    let engine = draft.engine();
    for _ in 0..6000 {
        job.update(&ctx, &engine, false, size);
        if let Some(cells) = job.cells() {
            return cells.to_vec();
        }
        assert!(job.refused.is_none(), "refused: {:?}", job.refused);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("the render did not finish in a minute");
}

/// The strip of `draft` is a line of samples along its swept axis, every one a march.
fn check_strip(draft: &Draft, along: ChartAxis) {
    let built = chart_preview::build(&draft.engine(), false).expect("built");
    let size = quick_render::strip_size(&built).expect("a 1D chart has a strip");
    let n = size[0].max(size[1]);
    let expected = match along {
        ChartAxis::Horizontal => [n, 1],
        ChartAxis::Vertical => [1, n],
    };
    assert_eq!(size, expected, "the strip lies along the swept axis");
    assert!(n > 1, "more than one sample along the axis");
    let cells = rendered(draft, size);
    assert_eq!(cells.len(), n, "one sample per value");
    assert!(
        cells.iter().all(Option::is_some),
        "a blank sample: {cells:?}"
    );
}

#[test]
fn one_d_chart_strip_renders_on_the_engine() {
    check_strip(&one_d(ChartAxis::Vertical), ChartAxis::Horizontal);
    check_strip(&one_d(ChartAxis::Horizontal), ChartAxis::Vertical);
    rejects("a strip read across the annotation axis", || {
        check_strip(&one_d(ChartAxis::Vertical), ChartAxis::Vertical)
    });
    let built = chart_preview::build(&Draft::default().engine(), false).expect("built");
    assert_eq!(quick_render::strip_size(&built), None, "a 2D chart's strip");
}

fn check_line(values: &[Option<f64>], swept: ChartAxis) {
    let rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 50.0));
    let runs = strip::polylines(values, rect, swept);
    assert_eq!(
        runs.len(),
        2,
        "a forbidden sample splits the line: {runs:?}"
    );
    let points: Vec<_> = runs.concat();
    let n = values.len() as f32;
    let placed: Vec<usize> = (0..values.len()).filter(|&i| values[i].is_some()).collect();
    for (p, &i) in points.iter().zip(&placed) {
        let along = (i as f32 + 0.5) / n;
        let at = match swept {
            ChartAxis::Horizontal => rect.min.x + along * rect.width(),
            ChartAxis::Vertical => rect.max.y - along * rect.height(),
        };
        let got = match swept {
            ChartAxis::Horizontal => p.x,
            ChartAxis::Vertical => p.y,
        };
        assert!((got - at).abs() < 1e-4, "sample {i} at {got}, not {at}");
    }
    let across = |p: egui::Pos2| match swept {
        ChartAxis::Horizontal => rect.max.y - p.y,
        ChartAxis::Vertical => p.x - rect.min.x,
    };
    let far = match swept {
        ChartAxis::Horizontal => rect.height(),
        ChartAxis::Vertical => rect.width(),
    };
    assert!(
        (across(points[1]) - far).abs() < 1e-4,
        "the largest reaches the far side"
    );
    assert!(across(points[0]).abs() < 1e-4, "zero is the near side");
}

#[test]
fn one_d_chart_line_geometry() {
    let values = [Some(0.0), Some(8.0), None, Some(4.0)];
    check_line(&values, ChartAxis::Horizontal);
    check_line(&values, ChartAxis::Vertical);
    rejects("a line with no gap", || {
        check_line(&[Some(0.0), Some(8.0), Some(4.0)], ChartAxis::Horizontal)
    });
}

fn check_preset(annotation: Option<ChartAxis>, kept: bool) {
    let mut d = Draft::default();
    d.composition.annotation = annotation;
    d.save();
    let saved = d.presets.last().expect("the saved preset").to_json();
    let back = chart_builder::Preset::from_json(&saved).expect("reads back");
    let want = if kept { annotation } else { None };
    assert_eq!(
        back.composition.annotation, want,
        "the annotation axis read back"
    );
}

#[test]
fn one_d_chart_preset_keeps_its_annotation_axis() {
    check_preset(Some(ChartAxis::Horizontal), true);
    check_preset(Some(ChartAxis::Vertical), true);
    rejects("a preset read back without its axis", || {
        check_preset(Some(ChartAxis::Vertical), false)
    });
}

/// Opens the Chart builder by the keys the screenshot suite's cases press, then Tab `tabs` times, ↓ `downs` times and
/// Enter: the dimension the draft is left at.
fn dimension_by_keys(tabs: usize, downs: usize) -> Option<ChartAxis> {
    use super::support::{headless, mock_app, press};
    use eframe::egui::{Key, Modifiers};
    let mut app = mock_app();
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    let open = [
        Key::Tab,
        Key::Enter,
        Key::ArrowRight,
        Key::ArrowRight,
        Key::Enter,
        Key::ArrowDown,
        Key::ArrowDown,
        Key::ArrowDown,
        Key::ArrowDown,
        Key::ArrowDown,
        Key::Enter,
    ];
    let keys = open
        .into_iter()
        .chain(std::iter::repeat_n(Key::Tab, tabs))
        .chain(std::iter::repeat_n(Key::ArrowDown, downs))
        .chain([Key::Enter]);
    for k in keys {
        press(&mut h, &mut app, k, Modifiers::NONE);
    }
    app.windows.chart.composition.annotation
}

fn check_keys(downs: usize) {
    assert_eq!(
        dimension_by_keys(3, downs),
        Some(ChartAxis::Vertical),
        "the keys reach the dimension"
    );
}

/// The `one_d` case of `fixtures/screenshot/03_chartbuilder` presses these keys: three Tabs to the Composition, eleven
/// ↓ to the dimension, Enter.
#[test]
fn one_d_chart_dimension_is_reached_by_keys() {
    check_keys(11);
    rejects("one ↓ short", || check_keys(10));
}
