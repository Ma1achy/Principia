//! The Inspector's readouts (render_gui_spec §G8; trajectory_viewing §4): the readout row of the IC, the scalar readout
//! at the cursor, and the plots of the energy error and the pair separations over the orbit, each against the orbit's
//! own time with the cursor marked.
//!
//! **Frames** (ic_inspector_scratchpad § "Measurement readouts"): the row's `z`, `α, β`, masses and `E · L_z` are the
//! IC's class, read off its canonical representative (`engine::inspector::readouts::Class`), so none moves under the
//! four handles, scale-all included; the round trip and the gauge error are the IC's own, as edited. The outcome and the
//! scalar readout are the orbit's `SimState` and its path at the cursor, the march of that same representative.
//!
//! The F₂ word is the field's: the picked pixel's word, carried by its sample. An edited IC is marched by
//! `computeICState`, which keeps no word, so it reads as a dash.

use eframe::egui::{self, vec2, Pos2, Rect, Sense, Stroke, Ui};
use engine::contract::display;
use engine::inspector::canonical::ghost;
use engine::inspector::ic_edit::PlainIc;
use engine::inspector::readouts::{class, gauge_error, pairs, Orbit};

use crate::explore::trajectory::BODY_COLOURS;

/// A value not computed, or not a number.
pub const DASH: &str = "—";

/// `x` in the readouts' short form, a dash where it is not finite.
fn short(x: f64) -> String {
    if x.is_finite() {
        format!("{x:.1e}")
    } else {
        DASH.to_owned()
    }
}

/// The side ratios' name: the side-ratio plane's own coordinates, bodies counted from 1.
pub const SIDE_RATIOS: &str = "r₂₃/r₁₃ · r₂₃/r₁₂";

/// The two side ratios, a dash for one over a side of 0.
pub fn side_ratios(ratios: [f64; 2]) -> String {
    let one = |x: f64| {
        if x.is_finite() {
            format!("{x:.4}")
        } else {
            DASH.to_owned()
        }
    };
    format!("{} · {}", one(ratios[0]), one(ratios[1]))
}

/// The readout row (trajectory_viewing §4's order), each `(name, value)`, of the IC `ic` as edited, its orbit and the
/// picked pixel's F₂ word `word`.
pub fn row(ic: &PlainIc, orbit: Option<&Orbit>, word: Option<&str>) -> Vec<(&'static str, String)> {
    let c = class(ic);
    let or_dash = |f: &dyn Fn(&engine::inspector::readouts::Class) -> String| {
        c.as_ref().map_or_else(|| DASH.to_owned(), f)
    };
    vec![
        (
            "latent z",
            // Four to a line: the eight in one line are wider than the window.
            or_dash(&|c| {
                let z: Vec<String> = c.z.iter().map(|v| format!("{v:+.3}")).collect();
                format!("{}\n{}", z[..4].join(" "), z[4..].join(" "))
            }),
        ),
        (
            "α, β",
            or_dash(&|c| format!("{:.3} · {:+.3}", c.alpha, c.beta)),
        ),
        (
            "masses",
            or_dash(&|c| {
                format!(
                    "{:.3} · {:.3} · {:.3}",
                    c.masses[0], c.masses[1], c.masses[2]
                )
            }),
        ),
        (
            "E · L_z",
            or_dash(&|c| format!("{:.3} · {:+.3}", c.energy, c.l_z)),
        ),
        (SIDE_RATIOS, or_dash(&|c| side_ratios(c.side_ratios))),
        (
            "outcome",
            orbit.and_then(Orbit::state_name).unwrap_or(DASH).to_owned(),
        ),
        (
            "F₂ word",
            word.filter(|w| !w.is_empty()).unwrap_or(DASH).to_owned(),
        ),
        (
            "round trip",
            ghost(ic).map_or_else(|| DASH.to_owned(), |g| short(g.error)),
        ),
        (
            "gauge",
            gauge_error(ic).map_or_else(|| DASH.to_owned(), short),
        ),
    ]
}

/// The scalar readout at the cursor `t` (trajectory_viewing §4): the march's `t_end_step`, its state once the cursor
/// has reached the end (`running` before), the escaper, `d_min` and its pair, and the drifts at the cursor.
pub fn at_cursor(orbit: &Orbit, t: f64) -> Vec<(&'static str, String)> {
    let at = orbit.at(t);
    let state = if at.ended {
        orbit.state_name().unwrap_or(DASH)
    } else {
        "running"
    };
    let d_min = orbit.d_min().map_or_else(
        || DASH.to_owned(),
        |(d, pair)| format!("{} · {}", short(d), pair.unwrap_or(DASH)),
    );
    vec![
        ("t", format!("{:.3}", at.t)),
        ("t_end_step", orbit.t_end_step().to_string()),
        ("state", state.to_owned()),
        ("escaper", orbit.escaper().unwrap_or(DASH).to_owned()),
        ("d_min", d_min),
        ("closest so far", short(at.closest)),
        ("|ΔE/E|", short(at.energy_error)),
        ("|ΔL_z|", short(at.l_drift)),
    ]
}

/// The x of the time `t` in `rect`, the orbit's span across it.
fn x_of(rect: Rect, t: f64, span: f64) -> f32 {
    rect.min.x + rect.width() * (t / span.max(f64::MIN_POSITIVE)) as f32
}

/// The cursor's line in a plot.
fn cursor_line(ui: &Ui, rect: Rect, t: f64, span: f64) {
    let x = x_of(rect, t, span);
    ui.painter_at(rect).line_segment(
        [Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())],
        Stroke::new(1.0, ui.visuals().weak_text_color()),
    );
}

/// The decade an energy error is drawn at: `log₁₀` of it, floored at 10⁻¹⁷ so an exact 0 has a place; `None` for a
/// value that is not a number or infinite.
fn decade(e: f64) -> Option<f64> {
    // Not `e.max(1e-17)` alone: it turns a NaN into the floor, where exact conservation is drawn.
    e.is_finite().then(|| libm::log10(e.max(1e-17)))
}

/// The energy error line's points in `rect`: each state's `|ΔE/E|` at its own time across, on a log axis from 10⁻¹⁷
/// to the orbit's largest finite error up; a value that is not finite at the top.
pub fn energy_points(rect: Rect, orbit: &Orbit) -> Vec<Pos2> {
    let span = orbit.span();
    let lo = libm::log10(1e-17);
    let hi = orbit
        .energy_error
        .iter()
        .filter_map(|e| decade(*e))
        .fold(lo, f64::max);
    orbit
        .times
        .iter()
        .zip(&orbit.energy_error)
        .map(|(s, e)| {
            let f = decade(*e).map_or(1.0, |d| (d - lo) / (hi - lo).max(1.0));
            Pos2::new(
                x_of(rect, *s, span),
                rect.bottom() - rect.height() * f as f32,
            )
        })
        .collect()
}

/// The energy error plot: [`energy_points`] in the hyperlink colour, the cursor marked. Returns the plot's rect.
pub fn energy_plot(ui: &mut Ui, orbit: &Orbit, t: f64) -> Rect {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, 0.0, ui.visuals().extreme_bg_color);
    ui.painter_at(rect).add(egui::Shape::line(
        energy_points(rect, orbit),
        Stroke::new(1.0, ui.visuals().hyperlink_color),
    ));
    cursor_line(ui, rect, t, orbit.span());
    rect
}

/// Pair `k`'s separation line's points in `rect`: each state's separation at its own time across, against the orbit's
/// largest finite separation up; a value that is not finite at the top.
pub fn separation_points(rect: Rect, orbit: &Orbit, k: usize) -> Vec<Pos2> {
    let span = orbit.span();
    let top = orbit
        .separations
        .iter()
        .flatten()
        .copied()
        .filter(|d| d.is_finite())
        .fold(f64::MIN_POSITIVE, f64::max);
    orbit
        .times
        .iter()
        .zip(&orbit.separations)
        .map(|(s, d)| {
            let f = if d[k].is_finite() { d[k] / top } else { 1.0 };
            Pos2::new(
                x_of(rect, *s, span),
                rect.bottom() - rect.height() * f as f32,
            )
        })
        .collect()
}

/// The pair separation plot: [`separation_points`] of each pair in [`pair_colour`], the cursor marked. Returns the
/// plot's rect.
pub fn separation_plot(ui: &mut Ui, orbit: &Orbit, t: f64) -> Rect {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, 0.0, ui.visuals().extreme_bg_color);
    for k in 0..pairs().len() {
        ui.painter_at(rect).add(egui::Shape::line(
            separation_points(rect, orbit, k),
            Stroke::new(1.0, pair_colour(k)),
        ));
    }
    cursor_line(ui, rect, t, orbit.span());
    rect
}

/// Pair `k`'s line colour: the colour of body `k`, the body the pair leaves out, so the three differ.
pub fn pair_colour(k: usize) -> egui::Color32 {
    BODY_COLOURS[k]
}

/// The pairs' names, 1-based, in the separation plot's order.
pub fn pair_names() -> [&'static str; 3] {
    [0, 1, 2].map(|k| display::pair_name(k).unwrap_or(DASH))
}
