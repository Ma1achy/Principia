//! The honest CPU / GPU comparison in the Inspector (honesty_precision §3; trajectory_viewing §5): the f32 run's
//! fate beside the f64 run's, the three pairs' marks, the reading of the fates, and the footnote; and the f32 run drawn
//! dashed over the f64 one on pane 2's sphere and in pane 3's real space.

use eframe::egui::{self, Pos2, Rect, Ui};
use engine::contract::display;
use engine::inspector::canonical::Hopf;
use engine::inspector::gpu_trace::{Comparison, Fates, Pair, Run};
use engine::inspector::readouts::Orbit;
use engine::render::lines::model::Dash;

use super::pane_canonical::SphereMap;
use crate::explore::trace_draw::{Look, Projected};
use crate::explore::trajectory::{fit, on_square, PanZoom, BODY_COLOURS};

/// trajectory_viewing §5's footnote, its honest form, verbatim.
pub const FOOTNOTE: &str = "The click inspector integrates each trajectory independently on the CPU in double \
precision. Where regular, this agrees with the map to high accuracy; where chaotic, the CPU (f64) and GPU (f32) \
trajectories diverge exponentially — as any two numerical integrations of a chaotic system must — and neither is the \
\"true\" path. The divergence is itself a measure of local unpredictability.";

/// The fates' reading (honesty_precision §3.3).
pub fn fates_text(f: Fates) -> &'static str {
    match f {
        Fates::Settled => "settled before the runs parted",
        Fates::AgreeAfterParting => "agree, but after parting: not evidence",
        Fates::AgreeUnseen => "agree, but one run ended first: not evidence",
        Fates::Undetermined => "not determined at f32 here",
    }
}

/// The pinned trajectory's one line in the Trajectory panel: the fates' reading and the f32–f64 faithful mark.
pub fn line(comparison: &Result<Comparison, String>) -> String {
    match comparison {
        Err(why) => format!("f32 / f64 · {why}"),
        Ok(c) => format!(
            "f32 / f64 · {} · faithful until t {}",
            fates_text(c.fates()),
            marks(c, &c.f32_f64).0
        ),
    }
}

fn fate(run: &Run) -> String {
    display::name_of(run.state, run.detail)
        .unwrap_or("—")
        .to_owned()
}

fn escaper(run: &Run) -> String {
    run.escaper()
        .and_then(display::body_name)
        .unwrap_or("—")
        .to_owned()
}

/// A pair's marks as read: "faithful until `t`" and "parted at `t`", or `> T` where the pair stayed within the mark
/// to its last landing compared, at `T`.
fn marks(c: &Comparison, p: &Pair) -> (String, String) {
    let last = p.chords.last().map_or(0.0, |(k, _)| c.time(*k));
    let at = |k: Option<u32>| k.map_or(format!("> {last:.2}"), |k| format!("{:.2}", c.time(k)));
    (at(p.faithful_until), at(p.parted_at))
}

/// The side-by-side rows: `(name, f64 value, f32 value)`.
pub fn side_by_side(c: &Comparison) -> Vec<(String, String, String)> {
    vec![
        ("outcome".into(), fate(&c.f64), fate(&c.f32)),
        ("escaper".into(), escaper(&c.f64), escaper(&c.f32)),
        (
            "t_end".into(),
            format!("{:.4}", c.f64.t_end),
            format!("{:.4}", c.f32.t_end),
        ),
    ]
}

/// The marks' rows, `(pair, faithful until, parted at)`, for the three pairs.
pub fn mark_rows(c: &Comparison) -> Vec<(String, String, String)> {
    [
        ("f32 – f64", &c.f32_f64),
        ("f64 – f64′", &c.f64_f64),
        ("f32 – f32′", &c.f32_f32),
    ]
    .into_iter()
    .map(|(name, p)| {
        let (a, b) = marks(c, p);
        (name.to_owned(), a, b)
    })
    .collect()
}

fn table(ui: &mut Ui, id: &str, head: [&str; 3], rows: &[(String, String, String)]) {
    egui::Grid::new(id).show(ui, |ui| {
        for h in head {
            ui.label(egui::RichText::new(h).monospace().weak());
        }
        ui.end_row();
        for (a, b, c) in rows {
            ui.label(egui::RichText::new(a).monospace().weak());
            ui.label(egui::RichText::new(b).monospace());
            ui.label(egui::RichText::new(c).monospace());
            ui.end_row();
        }
    });
}

/// The comparison's section: the f32 run's device, the fates side by side and their reading, the marks, the footnote;
/// or why there is none, or that it is running.
pub fn show(ui: &mut Ui, comparison: Option<&Result<Comparison, String>>) {
    match comparison {
        None => {
            ui.label(egui::RichText::new("running").monospace().weak());
        }
        Some(Err(why)) => {
            ui.label(egui::RichText::new(why).monospace().weak());
        }
        Some(Ok(c)) => {
            let device = if c.on_gpu {
                "GPU · survey kernel"
            } else {
                "host · survey lanes"
            };
            super::grid(
                ui,
                "inspector comparison device",
                &[("f32 run".to_owned(), device.to_owned())],
            );
            table(
                ui,
                "inspector comparison fates",
                ["", "CPU f64", "GPU f32"],
                &side_by_side(c),
            );
            super::grid(
                ui,
                "inspector comparison reading",
                &[("fates".to_owned(), fates_text(c.fates()).to_owned())],
            );
            table(
                ui,
                "inspector comparison marks",
                ["pair", "faithful until", "parted at"],
                &mark_rows(c),
            );
            ui.add(egui::Label::new(egui::RichText::new(FOOTNOTE).small().weak().italics()).wrap());
        }
    }
}

/// A path on a view with the times of its points.
type Timed = (Vec<Option<Pos2>>, Vec<(f64, usize)>);

/// A run's shape-sphere points on `map`, broken where `θ` wraps, with the landings' times.
fn sphere_line(map: &SphereMap, c: &Comparison, run: &Run) -> Timed {
    let (mut points, mut times) = (Vec::new(), Vec::new());
    let mut last: Option<f64> = None;
    for l in &run.landings {
        if !l.n.iter().all(|x| x.is_finite()) {
            points.push(None);
            last = None;
            continue;
        }
        let h = Hopf::of_n(l.n);
        if last.is_some_and(|t| (h.theta - t).abs() > std::f64::consts::PI) {
            points.push(None);
        }
        last = Some(h.theta);
        times.push((c.time(l.k), points.len()));
        points.push(Some(map.at(&h)));
    }
    (points, times)
}

/// The two curves on pane 2's sphere: the f64 run in the trace's own line, the f32 run dashed over it.
pub fn draw_sphere(ui: &Ui, rect: Rect, map: &SphereMap, c: &Comparison, look: Look<'_>) {
    let painter = ui.painter_at(rect);
    let f32_line = Some((MARK_F32, Dash::Pattern(vec![4.0, 3.0])));
    for (run, other) in [(&c.f64, None), (&c.f32, f32_line)] {
        let (points, marks) = sphere_line(map, c, run);
        let path = Projected {
            points: &points,
            shade: &[],
            marks: &marks,
        };
        look.shape(&painter, &path, other);
    }
}

/// The f32 run's colour on the sphere.
pub const MARK_F32: egui::Color32 = egui::Color32::from_rgb(255, 170, 60);

/// The f32 run's bodies dashed over pane 3's paths, in the orbit's fit and `view`.
pub fn draw_real(
    ui: &Ui,
    rect: Rect,
    orbit: &Orbit,
    view: &PanZoom,
    c: &Comparison,
    look: Look<'_>,
) {
    let painter = ui.painter_at(rect);
    let [x0, y0, x1, y1] = fit(&orbit.bodies);
    let to = |p: &[f64; 2]| {
        let x = 2.0 * (p[0] - x0) / (x1 - x0) - 1.0;
        let y = 2.0 * (p[1] - y0) / (y1 - y0) - 1.0;
        let [vx, vy] = view.apply([x, -y]);
        on_square(rect, [vx, -vy])
    };
    for (k, colour) in BODY_COLOURS.into_iter().enumerate() {
        let landings = || {
            c.f32
                .landings
                .iter()
                .filter(|l| l.r[k].iter().all(|x| x.is_finite()))
        };
        let points: Vec<Option<Pos2>> = landings().map(|l| Some(to(&l.r[k]))).collect();
        let marks: Vec<(f64, usize)> = landings().map(|l| c.time(l.k)).zip(0..).collect();
        let path = Projected {
            points: &points,
            shade: &[],
            marks: &marks,
        };
        look.body(
            &painter,
            &path,
            (colour, 0.9, 1.0),
            Dash::Pattern(vec![3.0, 3.0]),
        );
    }
}
