//! `mock_axis_labels` (render_gui_spec §G2, "Axis labels carry the short axis name and the range at each end"; §G1):
//! the figure's axis labels name each axis and its value at each end, in the strips beside the figure, never over it,
//! and their end values update after a pan. Each check also runs on an input it must reject (R-176, through
//! `rejects`).

use eframe::egui::{self, Event, Modifiers, PointerButton};
use engine::contract::sim_config::Plane;

use super::support::{headless, names, rejects};

/// The mock app with the axes at Ends only: the range at each end and the name, which these tests read.
fn mock_app() -> App<MockSide> {
    let mut app = super::support::mock_app();
    app.lines
        .set_axes(engine::render::lines::axes::Preset::EndsOnly);
    app
}
use crate::app::App;
use crate::capture::PIXELS_PER_POINT;
use crate::explore::axis_labels::{end_text, figure_in, strips, texts, Axis};
use crate::headless::{Headless, Name};
use crate::layout::Layout;
use crate::side::MockSide;

/// The names inside the strip under the figure, left to right.
fn strip_names(h: &mut Headless, app: &mut App<MockSide>) -> Vec<Name> {
    let strip = figure_strips(h)[1];
    let px = |v: f32| f64::from(v * PIXELS_PER_POINT);
    let mut inside: Vec<Name> = names(h, app)
        .into_iter()
        .filter(|n| {
            n.rect.is_some_and(|r| {
                r[0] >= px(strip.min.x) - 1.0
                    && r[2] <= px(strip.max.x) + 1.0
                    && r[1] >= px(strip.min.y) - 1.0
                    && r[3] <= px(strip.max.y) + 1.0
            })
        })
        .collect();
    // By centre: the name's rect spans the strip, justified, so its left edge ties with the low end's.
    inside.sort_by(|a, b| {
        a.rect
            .map(|r| r[0] + r[2])
            .partial_cmp(&b.rect.map(|r| r[0] + r[2]))
            .unwrap()
    });
    inside
}

fn strip_texts(h: &mut Headless, app: &mut App<MockSide>) -> Vec<String> {
    strip_names(h, app).into_iter().map(|n| n.name).collect()
}

/// A primary drag by `delta` from the figure's centre.
fn drag(h: &mut Headless, app: &mut App<MockSide>, delta: egui::Vec2) {
    let from = Layout::new(h.screen(), PIXELS_PER_POINT).figure.center();
    let to = from + delta;
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    for events in [
        vec![Event::PointerMoved(from)],
        vec![button(from, true)],
        vec![Event::PointerMoved(to)],
        vec![button(to, false)],
        Vec::new(),
    ] {
        let _ = h.frame(app, events);
    }
}

/// The figure, the view square in the canvas, and the strips under it and left of it.
fn figure_strips(h: &Headless) -> [egui::Rect; 3] {
    let layout = Layout::new(h.screen(), PIXELS_PER_POINT);
    let figure = figure_in(layout.figure, layout.field).0;
    let (x, y) = strips(figure);
    [figure, x, y]
}

/// The figure's span of the field.
fn span_now(h: &Headless) -> [f64; 4] {
    let layout = Layout::new(h.screen(), PIXELS_PER_POINT);
    figure_in(layout.figure, layout.field).1
}

/// The axes the strips read: the plane's over the figure's span of the field.
fn axes_now(h: &Headless, app: &App<MockSide>) -> [Axis; 2] {
    crate::explore::axis_labels::axes_over(&plane(app), span_now(h))
}

fn plane(app: &App<MockSide>) -> Plane {
    app.snapshot().sim.plane.clone()
}

#[test]
fn mock_axis_labels_name_each_axis_and_its_ends_beside_the_figure() {
    let mut app = mock_app();
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    let [horizontal, vertical] = axes_now(&h, &app);
    let [s0, t0, s1, t1] = span_now(&h);
    // The mock's chart, z_α × z_β at z₀ = (0.180, 0.31757693755701344, …), span 2 along each.
    let close = |a: &Axis, b: &Axis| {
        a.name == b.name && (a.low - b.low).abs() < 1e-12 && (a.high - b.high).abs() < 1e-12
    };
    let expected = Axis {
        name: "z_α".to_owned(),
        low: -0.82 + 2.0 * s0,
        high: -0.82 + 2.0 * s1,
    };
    assert!(close(&horizontal, &expected), "{horizontal:?}");
    rejects("the canvas's ends, wider than the figure", || {
        let [c0, _, c1, _] = Layout::new(h.screen(), PIXELS_PER_POINT).span(true);
        let canvas = Axis {
            low: -0.82 + 2.0 * c0,
            high: -0.82 + 2.0 * c1,
            ..expected.clone()
        };
        assert!(close(&horizontal, &canvas))
    });
    assert_eq!(
        vertical,
        Axis {
            name: "z_β".to_owned(),
            low: crate::mock::MOCK_Z0[1] - 1.0 + 2.0 * t0,
            high: crate::mock::MOCK_Z0[1] - 1.0 + 2.0 * t1
        }
    );
    let strip = strip_texts(&mut h, &mut app);
    let want: Vec<String> = texts(&horizontal, "→").into();
    assert_eq!(
        strip, want,
        "low end, name, high end, left to right, under the figure"
    );
    // The strip is the figure's, the view square: z_α reads −0.82 + 2s at its ends, s from 0 to 1.
    assert_eq!(want, ["−0.82", "z_α →", "+1.18"]);
    rejects("the vertical axis's texts", || {
        assert_eq!(strip, Vec::from(texts(&vertical, "→")));
    });
}

#[test]
fn mock_axis_labels_end_values_update_after_a_pan() {
    let mut app = mock_app();
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    let before = strip_texts(&mut h, &mut app);
    let [horizontal_before, vertical_before] = axes_now(&h, &app);
    drag(&mut h, &mut app, egui::vec2(-40.0, 30.0));
    let after = strip_texts(&mut h, &mut app);
    let [horizontal, vertical] = axes_now(&h, &app);
    assert_eq!(
        after,
        Vec::from(texts(&horizontal, "→")),
        "the strip reads the panned chart"
    );
    assert_ne!(after[0], before[0], "the low end moved");
    assert_ne!(after[2], before[2], "the high end moved");
    assert_eq!(after[1], before[1], "the name stays");
    // The picture follows the pointer: dragged left and down, the view moves right and up, and the values at the ends
    // rise along both axes.
    assert!(
        horizontal.low > horizontal_before.low && horizontal.high > horizontal_before.high,
        "{horizontal:?}"
    );
    assert!(
        vertical.low > vertical_before.low && vertical.high > vertical_before.high,
        "{vertical:?}"
    );
    rejects("the strip before the pan", || {
        assert_eq!(before, Vec::from(texts(&horizontal, "→")));
    });
}

#[test]
fn mock_axis_labels_end_text_signs_and_decimals() {
    assert_eq!(end_text(0.0, 2.0), "+0.00", "zero reads plus");
    assert_eq!(end_text(-0.25, 2.0), "−0.25", "a true minus");
    assert_eq!(end_text(0.25, 1.0), "+0.25", "a span of 1: two decimals");
    assert_eq!(end_text(0.25, 0.1), "+0.250", "a tenth: three");
    assert_eq!(
        end_text(0.25, 0.05),
        "+0.2500",
        "between a hundredth and a tenth: four"
    );
    assert_eq!(
        end_text(0.25, -0.1),
        "+0.250",
        "the span's sign does not count"
    );
    assert_eq!(end_text(0.5, 1e-20), "+0.500000000000", "at most twelve");
    assert_eq!(end_text(0.5, 0.0), "+0.500000000000", "a zero span: twelve");
    assert_eq!(end_text(0.5, 100.0), "+0.50", "at least two");
    rejects("a minus on zero", || {
        assert_eq!(end_text(0.0, 2.0), "−0.00")
    });
}

/// The vertical axis's three texts as drawn: each with its bounds on the screen and its angle.
fn vertical_texts(h: &mut Headless, app: &mut App<MockSide>) -> Vec<(String, egui::Rect, f32)> {
    let output = h.frame(app, Vec::new());
    output
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            egui::Shape::Text(text) => Some((
                text.galley.text().to_owned(),
                egui::Shape::Text(text.clone()).visual_bounding_rect(),
                text.angle,
            )),
            _ => None,
        })
        .collect()
}

/// Asserts that the vertical axis's texts read `texts`, turned to read upwards, in `strip`: the low end at its bottom,
/// the name at its middle, the high end at its top, each 4 points in from its end.
fn check_vertical(drawn: &[(String, egui::Rect, f32)], texts: &[String; 3], strip: egui::Rect) {
    let find = |t: &str| {
        drawn
            .iter()
            .find(|(s, _, _)| s == t)
            .unwrap_or_else(|| panic!("no `{t}` drawn"))
    };
    let [low, name, high] = texts.each_ref().map(|t| find(t));
    for (text, rect, angle) in [low, name, high] {
        assert!(
            (angle + std::f32::consts::FRAC_PI_2).abs() < 1e-6,
            "{text} turned to read upwards: {angle}"
        );
        assert!(
            rect.height() > rect.width(),
            "{text} runs up the strip: {rect:?}"
        );
        assert!(
            strip.expand(1.0).contains_rect(*rect),
            "{text} inside the strip {strip:?}: {rect:?}"
        );
    }
    assert!(
        (low.1.max.y - (strip.max.y - 4.0)).abs() < 1.0,
        "the low end at the bottom: {:?}",
        low.1
    );
    assert!(
        (high.1.min.y - (strip.min.y + 4.0)).abs() < 1.0,
        "the high end at the top: {:?}",
        high.1
    );
    assert!(
        (name.1.center().y - strip.center().y).abs() < 1.0,
        "the name at the middle: {:?}",
        name.1
    );
    for (_, rect, _) in [low, name, high] {
        assert!(
            (rect.center().x - strip.center().x).abs() < 1.0,
            "centred across the strip: {rect:?}"
        );
    }
}

#[test]
fn mock_axis_labels_vertical_axis_reads_upwards_beside_the_figure() {
    let mut app = mock_app();
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    let strip = figure_strips(&h)[2];
    let [_, vertical] = axes_now(&h, &app);
    let want = texts(&vertical, "→");
    // z_β ± 1.
    assert_eq!(want, ["−0.68", "z_β →", "+1.32"]);
    let drawn = vertical_texts(&mut h, &mut app);
    check_vertical(&drawn, &want, strip);
    let swapped = [want[2].clone(), want[1].clone(), want[0].clone()];
    rejects("the ends swapped", || {
        check_vertical(&drawn, &swapped, strip)
    });
}

#[test]
fn mock_axis_labels_decimals_follow_the_span() {
    let narrow = Axis {
        name: "z_α".to_owned(),
        low: 0.5,
        high: 0.501,
    };
    assert_eq!(
        texts(&narrow, "→"),
        ["+0.50000", "z_α →", "+0.50100"],
        "a span of a thousandth: five decimals"
    );
    rejects("the ends' ratio taken for their span", || {
        assert_eq!(texts(&narrow, "→")[0], "+0.50");
    });
}

#[test]
fn mock_axis_labels_start_at_01_mains_values() {
    assert_eq!(
        crate::mock::MOCK_Z0,
        // 01_main.png's values.
        [
            0.180,
            0.31757693755701344,
            0.0,
            -0.227,
            0.0,
            0.312,
            0.333,
            0.333
        ]
    );
    let mut app = mock_app();
    let mut h = headless();
    let texts = super::support::frame_texts(&mut h, &mut app);
    assert!(
        texts.iter().any(|t| t == "-0.227"),
        "z_q1 reads -0.227: {texts:?}"
    );
    rejects("z_q1 unsigned", || {
        assert!(texts.iter().any(|t| t == "0.227"))
    });
}

/// The computed axes the figure draws (`engine::computed_axes`): the primary scale on each side is the computed axis
/// of the window shown, a mixed name as it gives it, the marks and the dual ruler through the line system. Each check
/// also runs on an input it must reject (through `rejects`): a tick position or value equals the engine's to `1e-12`, a
/// name holds every non-zero term, a fold's mark stands at the fraction the engine gives, and a blend's two rulers draw
/// at `1 − s` and `s`.
mod computed_axes_drawn {
    use eframe::egui;
    use engine::computed_axes::{edge_axis, LinearWindow, Side, LATENT_NAMES};
    use engine::contract::sim_config::Plane;
    use engine::edge::table::declared;
    use engine::render::lines::axes::{MarkKind, LANDMARK_LENGTH_PX};

    use super::rejects;
    use crate::explore::axis_labels::{
        fit, hover_lines, shown, true_values, ChartLeaf, FigureAxes, FigureChart,
    };
    use crate::explore::lines::{axes_drawing, LinesState};

    const HOME: [f64; 4] = [0.0, 0.0, 1.0, 1.0];
    const PX: [f64; 2] = [600.0, 400.0];

    /// The plane of the capture's view: `z_α × z_β` at the origin, its half-extent 1 in each.
    fn plane() -> Plane {
        let mut q1 = [0.0; 8];
        let mut q2 = [0.0; 8];
        q1[0] = 0.5;
        q2[1] = 0.5;
        Plane {
            z0: [0.0; 8],
            q1,
            q2,
        }
    }

    /// `plane` with `q₁` tilted by `tilt` into `z_q0`, then both turned by `turn` in the figure.
    fn tilted(tilt: f64, turn: f64) -> Plane {
        let mut p = plane();
        p.q1[0] = 0.5 * tilt.cos();
        p.q1[2] = 0.5 * tilt.sin();
        let (q1, q2) = (p.q1, p.q2);
        for k in 0..8 {
            p.q1[k] = turn.cos() * q1[k] + turn.sin() * q2[k];
            p.q2[k] = -turn.sin() * q1[k] + turn.cos() * q2[k];
        }
        p
    }

    fn latent(plane: &Plane, span: [f64; 4]) -> FigureAxes {
        FigureAxes::compute(&FigureChart::latent(plane), span, PX, 56.0)
    }

    /// The computed axis of the plane's window shown over `span`, on `side`.
    fn engine_axis(
        plane: &Plane,
        span: [f64; 4],
        side: Side,
        want: usize,
    ) -> engine::computed_axes::EdgeAxis {
        edge_axis(&shown(&LinearWindow::latent(plane), span), side, want).expect("an axis")
    }

    /// The bottom scale's round values are the engine's ticks of the window shown, at home and at ×1000.
    fn primary_scale(offset: f64, edge: f64) {
        for span in [HOME, [0.4995, 0.4995, 0.5005, 0.5005]] {
            let axes = latent(&plane(), span);
            let scale = &axes.scales[0][0];
            let want = ((PX[0] / 56.0).round() as usize).clamp(2, 40);
            let axis = engine_axis(&plane(), span, Side::Bottom, want);
            let majors = scale.majors.as_ref().expect("computed round values");
            assert_eq!(
                majors.len(),
                axis.ticks.len(),
                "the ticks are not the computed axis's"
            );
            for (m, t) in majors.iter().zip(&axis.ticks) {
                assert!(
                    (m + offset - t.value).abs() <= 1e-12,
                    "a tick value is off the computed axis's"
                );
            }
            assert!(!majors.is_empty(), "no tick over the view");
            let (lo, hi) = (scale.low.min(scale.high), scale.low.max(scale.high));
            assert!(
                majors.iter().all(|m| *m >= lo * edge && *m <= hi * edge),
                "a tick lies outside the edge it labels"
            );
        }
    }

    #[test]
    fn computed_axes_drawn_primary_scale_is_the_computed_axis() {
        primary_scale(0.0, 1.0);
        rejects("every tick offset by 0.001", || primary_scale(0.001, 1.0));
        rejects("every tick outside its edge", || primary_scale(0.0, 1e-6));
    }

    /// A rotation and a tilt with a rotation name every non-zero term, and the hover gives each term's true value.
    #[test]
    fn computed_axes_drawn_mixed_names_name_every_term() {
        let names_both = |axes: &FigureAxes| {
            let name = &axes.rulers[0][0].axis.name;
            assert!(
                name.contains("z_α") && name.contains("z_β"),
                "a 30° rotation is named by one coordinate: {name}"
            );
        };
        names_both(&latent(&tilted(0.0, 30f64.to_radians()), HOME));
        rejects("an unrotated plane, whose axis has one term", || {
            names_both(&latent(&tilted(0.0, 0.0), HOME))
        });
        let both = latent(&tilted(40f64.to_radians(), 30f64.to_radians()), HOME);
        let name = &both.rulers[0][0].axis.name;
        for coordinate in ["z_α", "z_β", "z_q0"] {
            assert!(name.contains(coordinate), "{name} drops {coordinate}");
        }
        let values = true_values(&both, 0, 0.25);
        assert_eq!(values.len(), 3, "the hover omits a term");
        assert_eq!(
            hover_lines(&both, 0, 0.25).len(),
            3,
            "the hover's lines omit a term"
        );
        let axis = &both.rulers[0][0].axis;
        let summed: f64 = values.iter().map(|(_, v)| v).sum();
        let (a, b) = (axis.linear.unwrap()[0], axis.linear.unwrap()[1]);
        // The one number is in window units: it is not the sum of the terms' true values.
        assert!(
            (summed - (a + b * 0.25)).abs() > 1e-6,
            "the axis number is a sum of unlike quantities"
        );
    }

    /// No axis carries a domain word: a name is coordinate names, digits and signs.
    fn only_coordinates(name: &str) {
        let mut rest = name.to_owned();
        for c in LATENT_NAMES {
            rest = rest.replace(c, "");
        }
        assert!(
            rest.chars().all(|c| "0123456789.+−- e".contains(c)),
            "a domain word on an axis: {name}"
        );
    }

    #[test]
    fn computed_axes_drawn_no_domain_words() {
        for plane in [plane(), tilted(40f64.to_radians(), 30f64.to_radians())] {
            let axes = latent(&plane, HOME);
            for rulers in &axes.rulers {
                for r in rulers {
                    only_coordinates(&r.axis.name);
                }
            }
        }
        rejects("a name with a domain word", || only_coordinates("Energy"));
    }

    /// The Ends only preset reads the computed axis: the labels' ends are its values.
    #[test]
    fn computed_axes_drawn_ends_only_reads_the_computed_axis() {
        let span = [-0.25, 0.1, 1.5, 0.9];
        let labels = latent(&plane(), span).labels().expect("labels");
        let axis = engine_axis(&plane(), span, Side::Bottom, 2);
        let [a, b] = axis.linear.expect("linear");
        assert!((labels[0].low - a).abs() <= 1e-12 && (labels[0].high - (a + b)).abs() <= 1e-12);
        assert_eq!(labels[0].name, axis.name);
        rejects("an end read from the unit square", || {
            let home = latent(&plane(), HOME).labels().expect("labels");
            assert!(
                (labels[0].low - home[0].low).abs() <= 1e-12,
                "the end ignores the span"
            );
        });
    }

    /// `InvariantLE`'s spin edges unfold: a fold at each, drawn as the taller tick; the clamped `t < 0` is a constant run.
    fn invariant_chart(kinds_from_table: bool) -> FigureChart {
        let edges = declared("InvariantLE").expect("a registry chart");
        let kinds = std::array::from_fn(|a| {
            std::array::from_fn(|s| {
                if kinds_from_table {
                    edges[a][s].default
                } else {
                    engine::edge::Kind::Affine
                }
            })
        });
        FigureChart::Window(Box::new(ChartLeaf {
            window: LinearWindow::chart(["L_z", "t"], [0.5, 0.5], [0.5, 0.5]),
            kinds,
            squash: [[None; 2]; 2],
            paper: None,
        }))
    }

    fn folds(from_table: bool) {
        let span = [-0.5, -0.5, 1.5, 1.5];
        let axes = FigureAxes::compute(&invariant_chart(from_table), span, PX, 56.0);
        let landmarks: Vec<f64> = axes.scales[0][0]
            .marks
            .iter()
            .filter(|m| m.kind == MarkKind::Landmark)
            .map(|m| m.from)
            .collect();
        assert_eq!(
            landmarks,
            [0.25, 0.75],
            "the spin edges' folds are not marked"
        );
        let left = &axes.scales[1][0].marks;
        assert!(
            left.iter()
                .any(|m| m.kind == MarkKind::Constant && m.from == 0.0 && m.to == 0.25),
            "the clamped run is not a constant run"
        );
        let drawing = axes_drawing(
            &LinesState::default(),
            egui::Rect::from_min_max(egui::pos2(50.0, 40.0), egui::pos2(650.0, 440.0)),
            &axes.scales,
        );
        let taller = drawing
            .requests
            .iter()
            .filter(|r| {
                let [a, b] = [r.line.points[0], r.line.points[1]];
                ((b[1] - a[1]).abs() - LANDMARK_LENGTH_PX).abs() < 1e-9
            })
            .count();
        assert_eq!(taller, 2, "a fold is not a taller tick");
    }

    #[test]
    fn computed_axes_drawn_marks_at_folds_and_clamp_runs() {
        folds(true);
        rejects("every edge affine", || folds(false));
    }

    /// A blend draws the two charts' rulers at `1 − s` and `s` on one axis line: ticks outside for the starting chart,
    /// inside for the target, and a `gauge` end's paper scale on its own side.
    fn dual(s: f64, paper: Option<f64>) {
        let leaf = |paper| {
            Box::new(FigureChart::Window(Box::new(ChartLeaf {
                window: LinearWindow::latent(&plane()),
                kinds: [[engine::edge::Kind::Affine; 2]; 2],
                squash: [[None; 2]; 2],
                paper,
            })))
        };
        let chart = FigureChart::Blend {
            a: leaf(None),
            b: leaf(paper),
            s,
        };
        let axes = FigureAxes::compute(&chart, HOME, PX, 56.0);
        assert_eq!(axes.scales[0].len(), 2, "the blend has one ruler");
        let (a, b) = (&axes.scales[0][0], &axes.scales[0][1]);
        assert!(
            (a.fade - 0.6).abs() < 1e-12 && (b.fade - 0.4).abs() < 1e-12,
            "the shares are not 1 − s and s"
        );
        assert!(
            (b.low - 2.0 * a.low).abs() < 1e-12,
            "the paper scale is not its own end's"
        );
        let figure = egui::Rect::from_min_max(egui::pos2(50.0, 40.0), egui::pos2(650.0, 440.0));
        let drawing = axes_drawing(&LinesState::default(), figure, &axes.scales);
        let below = drawing
            .requests
            .iter()
            .filter(|r| r.line.points.iter().any(|p| p[1] > 440.0))
            .count();
        let above = drawing
            .requests
            .iter()
            .filter(|r| r.line.points.iter().all(|p| p[1] <= 440.0 && p[0] > 50.0))
            .count();
        assert!(
            below > 0 && above > 0,
            "the rulers are not on the two sides of one line"
        );
        assert_eq!(
            axes.labels().expect("labels")[0]
                .name
                .matches(" | ")
                .count(),
            1,
            "the names are not both given"
        );
    }

    #[test]
    fn computed_axes_drawn_dual_ruler_in_a_blend() {
        dual(0.4, Some(2.0));
        rejects("a blend at an end share", || dual(0.0, Some(2.0)));
        rejects("no paper scale", || dual(0.4, None));
    }

    /// A long mixed name is cut to the room between the end values, so it never reaches the controls beside the strip.
    fn name_fits(cut: bool) {
        let name = LATENT_NAMES
            .iter()
            .map(|n| format!("0.354 {n}"))
            .collect::<Vec<_>>()
            .join(" + ");
        let width = |t: &str| 7.0 * t.chars().count() as f32;
        let room = 240.0;
        let drawn = if cut {
            fit(&name, room, &width)
        } else {
            name.clone()
        };
        assert!(width(&drawn) <= room, "the name runs past its room");
        assert!(
            !cut || drawn.ends_with('…'),
            "a cut name carries no ellipsis"
        );
    }

    #[test]
    fn computed_axes_drawn_long_name_stays_in_its_room() {
        name_fits(true);
        rejects("the name drawn untruncated", || name_fits(false));
    }

    /// The app on the real engine writes the computed axis's name and ends beside the figure.
    #[test]
    fn computed_axes_drawn_on_the_real_engine() {
        use super::{headless, names};
        use crate::app::App;
        use crate::side::RealSide;
        let drawn = |plane: Option<engine::contract::sim_config::Plane>| -> Vec<String> {
            let (mut sim, render) = crate::real::start();
            if let Some(plane) = plane {
                sim.plane = plane;
            }
            let mut app = App::new(RealSide::new(sim, render), crate::capture::FORMAT);
            app.lines
                .set_axes(engine::render::lines::axes::Preset::EndsOnly);
            let mut h = headless();
            names(&mut h, &mut app)
                .into_iter()
                .map(|n| n.name)
                .collect()
        };
        let named = |texts: &[String]| {
            assert!(
                texts.iter().any(|t| t == "z_α →"),
                "the real figure does not name its axis z_α: {texts:?}"
            );
        };
        named(&drawn(None));
        rejects("a rotated plane, whose axis is named by two terms", || {
            named(&drawn(Some(tilted(0.0, 30f64.to_radians()))))
        });
    }
}
