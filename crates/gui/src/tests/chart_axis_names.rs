//! The figure names its axes on every chart (render_gui_spec §G2, "Axis labels carry the short axis name and the range
//! at each end"): the two axis names and the compass's H and V are the chart's registry names, the rulers' ends the
//! chart's own values through its window, and the names are drawn with the ticks on and off, in the strips beside the
//! figure, never over it. With the ticks on each name is a title centred on its axis beyond the tick labels, in the
//! label face, and no "a × b" name stands in the figure's corner.

use eframe::egui;
use engine::computed_axes::chart::ChartAxes;
use engine::contract::sim_config::{ChartId, SimConfig};
use engine::outcome_presets::Preset;

use super::support::{headless, rejects_with};
use crate::capture::PIXELS_PER_POINT;
use crate::explore::axis_labels::{
    axes_room, axis_names, figure_in, left_room, strips, title_font, titles, FigureAxes,
    FigureChart,
};
use crate::explore::compass;
use crate::layout::{Layout, AXIS_X_H, AXIS_Y_W};

const WHOLE: [f64; 4] = [0.0, 0.0, 1.0, 1.0];
const PX: [f64; 2] = [900.0, 900.0];

/// `p`'s key on the plane the app starts on, `z_α × z_β` untilted: switching to a preset changes the chart and keeps
/// the plane, as the app does.
fn preset_key(p: Preset) -> SimConfig {
    let mut sim = p.sim();
    sim.plane = crate::real::start().0.plane;
    sim
}

/// What the figure and the compass call `sim`'s axes: the two names, the rulers' names, the compass's H and V edge labels
/// and its component lines.
fn named(sim: &SimConfig, chart: &FigureChart) -> ([String; 2], [String; 2], Vec<String>) {
    let axes = FigureAxes::compute(chart, WHOLE, PX, 56.0);
    let rulers = [0, 1].map(|k| {
        axes.rulers[k]
            .first()
            .map_or_else(String::new, |r| r.axis.name.clone())
    });
    let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(500.0, 280.0));
    let drawn = compass::current(rect, sim, &compass::Compass::default());
    let mut cube = vec![drawn.labels[0].text.clone(), drawn.labels[2].text.clone()];
    cube.extend(
        drawn
            .axes
            .iter()
            .filter(|l| l.starts_with("H = ") || l.starts_with("V = "))
            .cloned(),
    );
    (axis_names(sim), rulers, cube)
}

/// Criterion: for every registered preset, the two axis names and the rulers' names are `h` and
/// `v`, and the compass reads "H h", "V v", "H = h", "V = v", where `(h, v)` are the chart's registry names
/// (`ChartAxes`, from its descriptor). The latent chart keeps "z_α × z_β". `latent` computes every one of them as the
/// latent plane's (the old fallback), which must fail.
fn names_hold(latent: bool) {
    for p in Preset::ALL {
        let sim = preset_key(p);
        let [h, v] = ChartAxes::of(&sim).expect("a registered chart").names;
        let shown = if latent {
            let mut on_plane = sim.clone();
            on_plane.chart.id = ChartId::Latent;
            named(&on_plane, &FigureChart::latent(&sim.plane))
        } else {
            named(&sim, &FigureChart::of(&sim))
        };
        let want = (
            [h.to_owned(), v.to_owned()],
            [h.to_owned(), v.to_owned()],
            vec![
                format!("H {h}"),
                format!("V {v}"),
                format!("H = {h}"),
                format!("V = {v}"),
            ],
        );
        assert_eq!(shown, want, "{}: not the registry's names", p.id());
    }
    let start = crate::real::start().0;
    assert_eq!(axis_names(&start), ["z_α".to_owned(), "z_β".to_owned()]);
}

#[test]
fn every_chart_is_named_by_its_registry_axes() {
    names_hold(false);
    rejects_with(
        "the latent plane's names",
        "not the registry's names",
        || names_hold(true),
    );
}

/// The rulers' ends over the whole square, each preset's own, worked from its key (not from `ChartAxes`).
fn ends_of(sim: &SimConfig) -> [[f64; 2]; 2] {
    let theta = |r: [f64; 2]| r.map(f64::to_degrees);
    let window = |k: usize| {
        let w = sim.chart.window;
        [w.centre[k] - w.half[k], w.centre[k] + w.half[k]]
    };
    match sim.chart.id {
        ChartId::Latent => panic!("not a registered chart"),
        // L_z is read on the top edge (the bottom is the apex row, L_z = 0); U = −1/(3√3), the equilateral triangle's.
        ChartId::InvariantLe { k_max, .. } => {
            let u = -1.0 / (3.0 * 3.0_f64.sqrt());
            let l = (2.0 * k_max).sqrt();
            [[-l, l], [u, u + k_max]]
        }
        ChartId::MassSimplex { .. } => [[0.0, 1.0], [0.0, 1.0]],
        ChartId::ThirdBody { .. } | ChartId::SideRatio { .. } | ChartId::SuvakovPlane { .. } => {
            [window(0), window(1)]
        }
        ChartId::BurrauThetaK {
            theta_range, k_max, ..
        } => [theta(theta_range), [0.0, k_max]],
        ChartId::BurrauThetaLz {
            theta_range,
            k,
            lz_fraction,
            ..
        } => {
            let l = lz_fraction * (2.0 * k).sqrt();
            [theta(theta_range), [-l, l]]
        }
        ChartId::BurrauThetaDeltaM { theta_range, .. } => [theta(theta_range), [0.0, 1.0]],
        // θ = 360°·s, φ = 180°·(1 − t).
        ChartId::ShapeSphere { .. } => [[0.0, 360.0], [180.0, 0.0]],
    }
}

/// Criterion, written before the run: for every registered preset the bottom and left rulers' ends are the chart's own
/// values at the window's ends ([`ends_of`]), to 1e-6 relative to `max(1, |value|)` (the key holds its parameters at
/// f32); every major lies inside its ruler's range, and on the `θ × K` chart (`K = K_max·v²`) the interior majors are not
/// placed linearly. Control: the latent plane's window, which reads −1 to 1 on every chart.
fn ends_hold(latent: bool) {
    for p in Preset::ALL {
        let sim = preset_key(p);
        let chart = if latent {
            FigureChart::latent(&sim.plane)
        } else {
            FigureChart::of(&sim)
        };
        let axes = FigureAxes::compute(&chart, WHOLE, PX, 56.0);
        for (k, want) in ends_of(&sim).into_iter().enumerate() {
            let scale = axes.scales[k].first().expect("a ruler");
            for (got, want) in [(scale.low, want[0]), (scale.high, want[1])] {
                assert!(
                    (got - want).abs() <= 1e-6 * want.abs().max(1.0),
                    "{} axis {k}: an end reads {got}, the chart's is {want}",
                    p.id()
                );
            }
            let (lo, hi) = (scale.low.min(scale.high), scale.low.max(scale.high));
            let majors = scale.majors.clone().unwrap_or_default();
            assert!(majors.len() >= 2, "{} axis {k}: {majors:?}", p.id());
            assert!(majors.iter().all(|m| (lo..=hi).contains(m)));
        }
    }
    let axes = FigureAxes::compute(
        &FigureChart::of(&Preset::BurrauThetaK.sim()),
        WHOLE,
        PX,
        56.0,
    );
    let k = &axes.scales[1][0];
    let at = k
        .positions
        .as_ref()
        .expect("K is placed where it takes its values");
    for (m, x) in k.majors.as_ref().unwrap().iter().zip(at) {
        assert!((x - (m / k.high).sqrt()).abs() < 1e-6, "K {m} at {x}");
    }
}

#[test]
fn every_charts_rulers_read_its_own_values() {
    ends_hold(false);
    rejects_with("the latent window", "the chart's is", || ends_hold(true));
}

/// A text drawn on a frame: its string, its bounds, its angle, its clip rect and its font's size.
#[derive(Clone, Debug)]
struct Text {
    text: String,
    rect: egui::Rect,
    angle: f32,
    clip: egui::Rect,
    size: f32,
}

/// The texts drawn on a frame, with their bounds and angles.
fn drawn_texts(sim: SimConfig, ticks: bool) -> (Vec<(String, egui::Rect, f32)>, Layout) {
    let (texts, layout) = clipped_texts(sim, ticks);
    (
        texts.into_iter().map(|(t, r, a, _)| (t, r, a)).collect(),
        layout,
    )
}

/// The texts drawn on a frame, with their bounds, angles and clip rects.
fn clipped_texts(
    sim: SimConfig,
    ticks: bool,
) -> (Vec<(String, egui::Rect, f32, egui::Rect)>, Layout) {
    let mode = if ticks { Lines::Ticks } else { Lines::EndsOnly };
    let (texts, layout) = texts_with(sim, mode, false);
    (
        texts
            .into_iter()
            .map(|t| (t.text, t.rect, t.angle, t.clip))
            .collect(),
        layout,
    )
}

/// The figure's lines: the axes' ticks (the default), their ends only, or the lines off.
#[derive(Clone, Copy, Debug)]
enum Lines {
    Ticks,
    EndsOnly,
    Off,
}

/// The texts drawn on a frame with the lines in `mode`, the quad lines overlay on where `quads` (its status line along
/// the canvas's top).
fn texts_with(sim: SimConfig, mode: Lines, quads: bool) -> (Vec<Text>, Layout) {
    texts_split(sim, mode, quads, &crate::layout::Splits::default())
}

/// [`texts_with`] with the splitters at `splits`.
fn texts_split(
    sim: SimConfig,
    mode: Lines,
    quads: bool,
    splits: &crate::layout::Splits,
) -> (Vec<Text>, Layout) {
    let ticks = matches!(mode, Lines::Ticks);
    let render = crate::real::start().1;
    let side = if quads {
        // The status line needs a quad drawn: a canvas, and the CPU's field at a short horizon and 16 texels a side.
        let mut sim = sim;
        sim.horizon.t = 1.0;
        let canvas = std::sync::Arc::new(
            crate::real::RealCanvas::open(&engine::field::Field {
                size: [2, 2],
                outcomes: vec![Default::default(); 4],
            })
            .expect("a GPU adapter for the real canvas"),
        );
        crate::side::RealSide::with_canvas(sim, render, canvas).following(
            engine::quadtree::march::Threaded::new(std::sync::Arc::new(engine::field::Cpu)),
        )
    } else {
        crate::side::RealSide::new(sim, render)
    };
    let mut app = crate::app::App::new(side, crate::capture::FORMAT);
    app.windows.run.quality.set_n(16);
    app.splits = *splits;
    if !ticks {
        app.lines
            .set_axes(engine::render::lines::axes::Preset::EndsOnly);
    }
    if matches!(mode, Lines::Off) {
        app.lines.visible = false;
    }
    if quads {
        use engine::contract::set_field::{Edit, RenderField, SetField};
        app.set_field(SetField {
            edit: Edit::Render(RenderField::Overlays(
                engine::contract::render_state::Overlays {
                    quad_lines: true,
                    ..Default::default()
                },
            )),
            no_history: true,
        });
    }
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    let end = std::time::Instant::now() + std::time::Duration::from_secs(120);
    while quads && crate::side::EngineSide::quad_overlay(app.side()).is_none() {
        assert!(std::time::Instant::now() < end, "no quad came in");
        std::thread::sleep(std::time::Duration::from_millis(2));
        let _ = h.frame(&mut app, Vec::new());
    }
    let output = h.frame(&mut app, Vec::new());
    let texts = output
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            egui::Shape::Text(text) => Some(Text {
                text: text.galley.text().to_owned(),
                rect: egui::Shape::Text(text.clone()).visual_bounding_rect(),
                angle: text.angle,
                clip: clipped.clip_rect,
                size: text
                    .galley
                    .job
                    .sections
                    .first()
                    .map_or(0.0, |s| s.format.font_id.size),
            }),
            _ => None,
        })
        .collect();
    (
        texts,
        Layout::with_splits(h.screen(), PIXELS_PER_POINT, splits),
    )
}

/// Criterion: on the ends-only frame, each of `names` is drawn as "name →", inside its strip (under the figure for the
/// horizontal, left of it for the vertical, turned to read upwards), never over the figure.
fn names_drawn(drawn: &(Vec<(String, egui::Rect, f32)>, Layout), names: [&str; 2]) {
    let (texts, layout) = drawn;
    let (figure, _) = figure_in(layout.figure, layout.field);
    let (strip_x, strip_y) = strips(figure);
    let find = |name: &str| {
        let text = format!("{name} →");
        texts
            .iter()
            .find(|(t, _, _)| *t == text)
            .unwrap_or_else(|| {
                panic!(
                    "no name `{text}` drawn: {:?}",
                    texts.iter().map(|t| &t.0).collect::<Vec<_>>()
                )
            })
            .clone()
    };
    let (h, v) = (find(names[0]), find(names[1]));
    for ((_, rect, _), strip) in [(&h, strip_x), (&v, strip_y)] {
        assert!(
            strip.expand(1.0).contains_rect(*rect),
            "a name outside its strip: {rect:?}"
        );
        assert!(
            !figure.shrink(1.0).intersects(*rect),
            "a name over the figure: {rect:?}"
        );
    }
    assert!(
        (v.2 + std::f32::consts::FRAC_PI_2).abs() < 1e-6,
        "the vertical name reads upwards"
    );
}

/// A point's share of a physical pixel at the capture's scale: the tolerance of "centred within a pixel".
const PIXEL: f32 = 1.0 / PIXELS_PER_POINT;

/// The two titles of `texts`, `want` (horizontal then vertical), each the text of that string in the axes' room
/// ([`axes_room`]; a panel's label of the same name lies outside it); panics naming the missing one.
fn find_titles(texts: &[Text], want: &[String; 2], layout: &Layout) -> [Text; 2] {
    let (figure, _) = figure_in(layout.figure, layout.field);
    let room = axes_room(figure, left_room(figure, layout.axis_y)).expand(0.5);
    want.clone().map(|w| {
        texts
            .iter()
            .find(|t| t.text == w && room.contains_rect(t.rect))
            .unwrap_or_else(|| {
                panic!(
                    "no title `{w}` drawn: {:?}",
                    texts.iter().map(|t| &t.text).collect::<Vec<_>>()
                )
            })
            .clone()
    })
}

/// Criterion, written before the run: with the ticks on, the titles `rects` (horizontal then vertical) are centred on
/// their axes, the horizontal one's centre within a pixel ([`PIXEL`]) of the figure's across and the vertical one's
/// within a pixel of its up; each lies in the axes' room ([`axes_room`]) and clear of the figure, beyond its ruler's
/// tick labels (under the lowest, left of the leftmost); and no other text drawn on the frame, the tick labels and the
/// quad lines' status line among them, touches either.
fn titles_placed(rects: [egui::Rect; 2], texts: &[Text], layout: &Layout) {
    let (figure, _) = figure_in(layout.figure, layout.field);
    let room = axes_room(figure, left_room(figure, layout.axis_y));
    let [h, v] = rects;
    assert!(
        (h.center().x - figure.center().x).abs() <= PIXEL,
        "the horizontal title is not centred on its axis: {h:?}, the figure {figure:?}"
    );
    assert!(
        (v.center().y - figure.center().y).abs() <= PIXEL,
        "the vertical title is not centred on its axis: {v:?}, the figure {figure:?}"
    );
    let plain: Vec<_> = texts
        .iter()
        .map(|t| (t.text.clone(), t.rect, t.angle))
        .collect();
    let [under, left] = tick_labels(&plain, figure, left_room(figure, layout.axis_y));
    assert!(under.len() >= 3 && left.len() >= 3, "too few tick labels");
    assert!(
        under.iter().all(|r| r.max.y <= h.min.y),
        "a tick label below the title"
    );
    assert!(
        left.iter().all(|r| r.min.x >= v.max.x),
        "a tick label left of the title"
    );
    for r in [h, v] {
        assert!(
            room.expand(0.5).contains_rect(r),
            "a title off its strip: {r:?}"
        );
        assert!(!figure.intersects(r), "a title over the figure: {r:?}");
        for t in texts {
            if t.rect != h && t.rect != v {
                assert!(!t.rect.intersects(r), "`{}` drawn over a title", t.text);
            }
        }
    }
}

/// The old placement, kept here as a control: each title at its strip's high end, 4 points in from the figure's corner,
/// the vertical one at the figure's top.
fn end_placed(rects: [egui::Rect; 2], layout: &Layout) -> [egui::Rect; 2] {
    let (figure, _) = figure_in(layout.figure, layout.field);
    let (strip_x, strip_y) = strips(figure);
    let [h, v] = rects;
    [
        egui::Rect::from_min_size(
            egui::pos2(
                figure.max.x - 4.0 - h.width(),
                strip_x.center().y - 0.5 * h.height(),
            ),
            h.size(),
        ),
        egui::Rect::from_min_size(
            egui::pos2(strip_y.center().x - 0.5 * v.width(), figure.min.y + 4.0),
            v.size(),
        ),
    ]
}

/// Every axis is titled, centred on it, on the latent plane, the `(L_z, E)` chart and the Burrau `θ × K` chart, whose
/// `θ` reads its unit, in the UI's label face (the body text's size, not the ticks'), the vertical title reading
/// upwards. Controls: the same titles placed at their strips' ends, as they were, are not centred; the names without
/// their units are not the titles.
#[test]
fn the_titles_are_centred_on_their_axes() {
    let cases = [
        (crate::real::start().0, ["z_α", "z_β"]),
        (preset_key(Preset::LzEnergy), ["L_z", "E"]),
        (preset_key(Preset::BurrauThetaK), ["θ (°)", "K"]),
    ];
    let body = title_font(&headless().ctx.global_style()).size;
    for (sim, want) in cases {
        let want = want.map(str::to_owned);
        assert_eq!(titles(&sim), want, "not the axes' names with their units");
        if want[0].contains('(') {
            rejects_with("the names without their units", "with their units", || {
                assert_eq!(
                    axis_names(&sim),
                    want,
                    "not the axes' names with their units"
                )
            });
        }
        let (texts, layout) = texts_with(sim, Lines::Ticks, false);
        let [h, v] = find_titles(&texts, &want, &layout);
        for t in [&h, &v] {
            assert_eq!(t.size, body, "`{}` is not in the label face", t.text);
            assert!(
                t.rect.height().min(t.rect.width()) <= crate::layout::AXIS_TITLE,
                "`{}` is deeper than its band: {:?}",
                t.text,
                t.rect
            );
        }
        assert!(h.angle.abs() < 1e-6, "the horizontal title is turned");
        assert!(
            (v.angle + std::f32::consts::FRAC_PI_2).abs() < 1e-6,
            "the vertical title reads upwards"
        );
        titles_placed([h.rect, v.rect], &texts, &layout);
        rejects_with(
            "titles at the strips' ends",
            "not centred on its axis",
            || titles_placed(end_placed([h.rect, v.rect], &layout), &texts, &layout),
        );
    }
}

/// With the quad lines overlay on, its status line runs along the canvas's top: the titles stay clear of it. Control: the
/// vertical title at the top of its strip, where it was, lies under the status line.
#[test]
fn the_titles_keep_clear_of_the_status_line() {
    let sim = preset_key(Preset::BurrauThetaK);
    let want = titles(&sim);
    let (texts, layout) = texts_with(sim, Lines::Ticks, true);
    let status = texts
        .iter()
        .find(|t| t.text.contains(" quads of "))
        .expect("the status line drawn")
        .clone();
    let [h, v] = find_titles(&texts, &want, &layout);
    titles_placed([h.rect, v.rect], &texts, &layout);
    let ended = end_placed([h.rect, v.rect], &layout)[1];
    rejects_with(
        "the vertical title at the strip's top",
        "over a title",
        || {
            assert!(
                !status.rect.intersects(ended),
                "`{}` drawn over a title",
                status.text
            )
        },
    );
}

/// Criterion: nothing is drawn in the figure's header strip at the defaults, the chart's "a × b" name included; the
/// axes' titles name the axes. Control: the frame with the corner name drawn in the header, as it was, fails.
fn no_corner_label(texts: &[Text], layout: &Layout) {
    for t in texts {
        assert!(
            !layout.header.contains(t.rect.center()),
            "`{}` drawn in the figure's corner",
            t.text
        );
    }
}

#[test]
fn no_corner_label_names_the_chart() {
    for sim in [crate::real::start().0, preset_key(Preset::BurrauThetaK)] {
        let (texts, layout) = texts_with(sim, Lines::Ticks, false);
        no_corner_label(&texts, &layout);
        let mut with = texts.clone();
        with.push(Text {
            text: "θ × K".to_owned(),
            rect: egui::Rect::from_min_size(
                layout.header.min + egui::vec2(6.0, 4.0),
                egui::vec2(30.0, 12.0),
            ),
            angle: 0.0,
            clip: layout.header,
            size: 9.0,
        });
        rejects_with("the corner name drawn", "in the figure's corner", || {
            no_corner_label(&with, &layout)
        });
    }
}

/// Every axis is named at ends only, on the latent plane, the `(L_z, E)` chart and a Burrau chart. Control: the latent
/// plane's names on the `(L_z, E)` chart are not drawn.
#[test]
fn the_figure_names_its_axes_at_ends_only() {
    let cases = [
        (crate::real::start().0, ["z_α", "z_β"]),
        (preset_key(Preset::LzEnergy), ["L_z", "E"]),
        (preset_key(Preset::BurrauThetaK), ["θ", "K"]),
    ];
    for (sim, names) in &cases {
        names_drawn(&drawn_texts(sim.clone(), false), *names);
    }
    let lz = drawn_texts(preset_key(Preset::LzEnergy), false);
    rejects_with(
        "the latent names on (L_z, E)",
        "no name `z_α →` drawn",
        || names_drawn(&lz, ["z_α", "z_β"]),
    );
}

/// Criterion: with the ticks on and the figure narrowed by the Trajectory panel's splitter, a mixed name of eight terms
/// is cut to at most the figure's width, ending in "…", and stays in its strip. Control: the same check on the whole
/// name, which is wider than that.
#[test]
fn a_long_title_is_cut_to_its_room() {
    let mut sim = crate::real::start().0;
    sim.plane.q1 = [0.5, 0.4, 0.3, 0.3, 0.3, 0.3, 0.3, 0.3];
    let name = titles(&sim)[0].clone();
    let mut splits = crate::layout::Splits::default();
    splits.set(crate::layout::Splitter::FigureTrajectory, 0.62);
    let (texts, layout) = texts_split(sim, Lines::Ticks, false, &splits);
    let (figure, _) = figure_in(layout.figure, layout.field);
    let room = axes_room(figure, left_room(figure, layout.axis_y));
    let fits = |text: &str, rect: egui::Rect| {
        assert!(
            rect.width() <= figure.width() + 1.0,
            "`{text}` is wider than its room: {rect:?}"
        );
        assert!(room.expand(1.0).contains_rect(rect));
    };
    let cut = texts
        .iter()
        .find(|t| t.text.ends_with('…') && room.expand(1.0).contains_rect(t.rect))
        .expect("the long title drawn cut")
        .clone();
    assert!(name.starts_with(cut.text.trim_end_matches('…')));
    fits(&cut.text, cut.rect);
    let whole = egui::Rect::from_min_size(
        cut.rect.min,
        egui::vec2(
            cut.rect.width() * name.chars().count() as f32 / (cut.text.chars().count() - 1) as f32,
            cut.rect.height(),
        ),
    );
    rejects_with("the whole name", "wider than its room", || {
        fits(&name, whole)
    });
}

/// The tick labels drawn on a frame that read as numbers: those under the figure, within its strip's depth of the edge,
/// and those left of it, right of `left` ([`left_room`]); beyond those lie the panels' numbers.
fn tick_labels(
    texts: &[(String, egui::Rect, f32)],
    figure: egui::Rect,
    left: f32,
) -> [Vec<egui::Rect>; 2] {
    let numbers = texts
        .iter()
        .filter(|(t, _, a)| *a == 0.0 && t.replace('−', "-").parse::<f64>().is_ok())
        .map(|(_, r, _)| *r);
    let under = numbers
        .clone()
        .filter(|r| {
            (figure.max.y..=figure.max.y + AXIS_X_H).contains(&r.min.y)
                && (figure.min.x - 1.0..=figure.max.x + 1.0).contains(&r.center().x)
        })
        .collect();
    let left = numbers
        .filter(|r| {
            (figure.min.x - 2.0 * AXIS_Y_W..=figure.min.x).contains(&r.max.x)
                && r.min.x >= left
                && (figure.min.y..=figure.max.y).contains(&r.center().y)
        })
        .collect();
    [under, left]
}

/// Criterion: on each axis, the gap between the ticks and the figure's edge is 0: each label stands off the edge by the
/// tick's length and the label's gap ([`TICK_REACH`]) and no more, to within the text box's padding (2 pt) under the
/// figure and half a point left of it, and each axis has at least three labels.
fn rulers_hug(labels: &[Vec<egui::Rect>; 2], figure: egui::Rect) {
    for (k, rects) in labels.iter().enumerate() {
        assert!(rects.len() >= 3, "axis {k} has {} labels", rects.len());
        for r in rects {
            let gap = if k == 0 {
                r.min.y - figure.max.y
            } else {
                figure.min.x - r.max.x
            } - TICK_REACH;
            let room = if k == 0 { 2.5 } else { 0.5 };
            assert!(
                (-0.5..=room).contains(&gap),
                "axis {k}'s ticks stand {gap} pt off the figure's edge: {r:?}"
            );
        }
    }
}

/// A major tick's length and the gap from its end to its label, in points, at the default axes.
const TICK_REACH: f32 = 7.0 + 5.0;

/// Both rulers stand against the figure's own edges, the view square's, wherever the square sits in a wider canvas: the
/// gap between each axis's ticks and the figure's edge is 0, on the latent plane and on the `(L_z, E)` chart. Control:
/// the same labels moved to the canvas's edges, where the strips stood, fail.
#[test]
fn both_rulers_stand_against_the_figure() {
    for sim in [crate::real::start().0, preset_key(Preset::LzEnergy)] {
        let (texts, layout) = drawn_texts(sim, true);
        let (figure, _) = figure_in(layout.figure, layout.field);
        assert!(
            figure.min.x - layout.figure.min.x > 10.0,
            "the square fills the canvas, so the check can't tell the edges apart: {figure:?} in {:?}",
            layout.figure
        );
        let labels = tick_labels(&texts, figure, left_room(figure, layout.axis_y));
        rulers_hug(&labels, figure);
        let shift = egui::vec2(
            layout.figure.min.x - figure.min.x,
            layout.figure.max.y - figure.max.y,
        );
        let at_canvas = [
            labels[0]
                .iter()
                .map(|r| r.translate(egui::vec2(0.0, shift.y)))
                .collect(),
            labels[1]
                .iter()
                .map(|r| r.translate(egui::vec2(shift.x, 0.0)))
                .collect(),
        ];
        rejects_with(
            "the strip at the canvas's edge",
            "off the figure's edge",
            || rulers_hug(&at_canvas, figure),
        );
    }
}

/// Criterion: every tick label of both rulers is drawn whole: each point of its box (its corners and centre, a
/// quarter point in) lies inside the clip of some copy of it, wherever its copies are drawn (the strips, the corner
/// under the vertical strip, the canvas). Checked on the latent plane, whose `−1` at both rulers' low ends overhangs the
/// corner. Control: the copies drawn in the corner dropped, the low ends are cut.
fn labels_whole(
    texts: &[(String, egui::Rect, f32, egui::Rect)],
    figure: egui::Rect,
    left: f32,
    corner: bool,
) {
    let corner_rect = egui::Rect::from_min_max(
        egui::pos2(left, figure.max.y),
        egui::pos2(figure.min.x, figure.max.y + AXIS_X_H),
    );
    let copies: Vec<_> = texts
        .iter()
        .filter(|(_, _, _, clip)| corner || *clip != corner_rect)
        .collect();
    let plain: Vec<_> = texts
        .iter()
        .map(|(t, r, a, _)| (t.clone(), *r, *a))
        .collect();
    let [under, left] = tick_labels(&plain, figure, left);
    assert!(under.len() >= 2 && left.len() >= 2);
    for rect in under.iter().chain(&left) {
        let r = rect.shrink(0.25);
        for p in [r.min, r.max, r.left_bottom(), r.right_top(), r.center()] {
            assert!(
                copies
                    .iter()
                    .any(|(_, c, _, clip)| c == rect && clip.contains(p)),
                "a tick label cut by its clip at {p:?}: {rect:?}"
            );
        }
    }
}

#[test]
fn every_tick_label_is_drawn_whole() {
    let (texts, layout) = clipped_texts(crate::real::start().0, true);
    let (figure, _) = figure_in(layout.figure, layout.field);
    let left = crate::explore::axis_labels::left_room(figure, layout.axis_y);
    labels_whole(&texts, figure, left, true);
    rejects_with("the corner's copies dropped", "cut by its clip", || {
        labels_whole(&texts, figure, left, false)
    });
}

/// The mock app's capture on the GPU with the lines in `mode`, the egui layer hidden (F3) where `f3`; the same frames
/// either way.
fn shot_with(
    canvas: &std::sync::Arc<crate::mock::canvas::MockCanvas>,
    mode: Lines,
    f3: bool,
) -> Vec<u8> {
    let side = crate::side::MockSide::new(crate::mock::MockEngine::frozen(), Some(canvas.clone()));
    let mut app = crate::app::App::new(side, crate::capture::FORMAT);
    match mode {
        Lines::Ticks => {}
        Lines::EndsOnly => app
            .lines
            .set_axes(engine::render::lines::axes::Preset::EndsOnly),
        Lines::Off => app.lines.visible = false,
    }
    let mut h = crate::headless::Headless::new(crate::capture::SIZE, PIXELS_PER_POINT);
    let keys = crate::capture::key(egui::Key::F3, egui::Modifiers::NONE);
    let mut frames = vec![Vec::new(), Vec::new()];
    if f3 {
        frames.extend(keys);
    } else {
        frames.extend(keys.iter().map(|_| Vec::new()));
    }
    frames.extend([Vec::new(), Vec::new()]);
    for events in frames {
        let _ = h.frame(&mut app, events);
    }
    crate::capture::render_frame(canvas, &mut app, &mut h).rgba
}

/// Criterion: the capture differs from the layer-hidden one (F3) somewhere over `rect`, whose pixels the layer shown
/// leaves alone but for what it draws there.
fn drawn_over(shown: &[u8], hidden: &[u8], rect: [usize; 4], what: &str) {
    use super::f3_fills_window_mock::pixel;
    let differs = (rect[1]..rect[3])
        .any(|y| (rect[0]..rect[2]).any(|x| pixel(shown, x, y) != pixel(hidden, x, y)));
    assert!(differs, "{what}: nothing drawn over the canvas in {rect:?}");
}

/// With the ticks on, at ends only and with the lines off, the vertical axis is drawn where its strip lies over the
/// canvas (the figure's layer paints it; the canvas covers the panel's copy): over that part of the strip the capture
/// differs from the layer-hidden capture. Control: the same check on the canvas's right margin, a strip of the same width
/// right of the square, where nothing is drawn.
#[test]
fn the_vertical_axis_stands_over_the_canvas_in_every_mode() {
    use super::f3_fills_window_mock::{canvas, layout, px};
    let canvas = canvas();
    let l = layout();
    let (figure, _) = figure_in(l.figure, l.field);
    let strip = strips(figure).1.intersect(l.figure);
    assert!(
        strip.width() > 4.0,
        "the strip lies off the canvas: {strip:?}"
    );
    let mirror = egui::Rect::from_min_max(
        egui::pos2(figure.max.x, strip.min.y),
        egui::pos2(figure.max.x + strip.width(), strip.max.y),
    );
    // In the canvas's whole pixels: a rect rounded past the canvas's edge would read the panel beside it.
    let c = px(l.figure);
    let inside = |r: egui::Rect| {
        let r = px(r);
        [
            r[0].max(c[0]),
            r[1].max(c[1]),
            r[2].min(c[2]),
            r[3].min(c[3]),
        ]
    };
    for mode in [Lines::Ticks, Lines::EndsOnly, Lines::Off] {
        let hidden = shot_with(&canvas, mode, true);
        let shown = shot_with(&canvas, mode, false);
        drawn_over(&shown, &hidden, inside(strip), &format!("{mode:?}"));
        rejects_with("the right margin", "nothing drawn over the canvas", || {
            drawn_over(&shown, &hidden, inside(mirror), "the right margin")
        });
    }
}

/// Criterion: on the default layout, where the canvas is wider than the square, neither ruler's hover strip reaches into
/// the canvas (the figure hovers there, the plane past the square included), and the vertical one is the labels' room
/// left of the canvas, at least as wide as the layout's own vertical strip less a point. Control: the strips the rulers
/// are drawn in, which lie over the canvas's margin, fail.
fn hovers_apart(x: egui::Rect, y: egui::Rect, layout: &Layout) {
    for r in [x, y] {
        assert!(
            !r.intersects(layout.figure.shrink(0.5)),
            "a ruler's hover over the canvas: {r:?}"
        );
    }
    assert!(y.width() >= layout.axis_y.width() - 1.0, "{y:?}");
}

#[test]
fn the_rulers_hover_off_the_canvas() {
    let layout = Layout::new(headless().screen(), PIXELS_PER_POINT);
    let (figure, _) = figure_in(layout.figure, layout.field);
    let s = strips(figure);
    let left = crate::explore::axis_labels::left_room(figure, layout.axis_y);
    let (x, y) = crate::explore::axis_labels::hover_strips(s, layout.figure, left);
    hovers_apart(x, y, &layout);
    rejects_with(
        "the drawn strips",
        "a ruler's hover over the canvas",
        || hovers_apart(s.0, s.1, &layout),
    );
}
