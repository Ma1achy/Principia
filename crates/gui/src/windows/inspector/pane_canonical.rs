//! Pane 2 of the Inspector: the canonical representative of the IC pane 1 holds, recomputed from that IC on every edit
//! ([`canonical`]), never read off the orbit's sample (trajectory_viewing §4; render_gui_spec §G8).
//!
//! **Bodies** ([`draw_bodies`]): the representative's three bodies in its own gauge (the centre of mass at the origin,
//! `P = 0`, `ρ̃` on `+x`), with MOMENTUM arrows `p = m·v` (the chart's input is the Jacobi momenta `p_ρ`, `p_λ`: the
//! `q`, not a velocity), the shared figure (triangle, Jacobi frame, angles, centre of mass) and the `√I = 1` stamp: the
//! quantity pinned is the mass-weighted hyperradius, not the particle-position scale. The frame is centred on the
//! origin and fits the positions, so a configuration at 10⁴ times the size and at 10⁻⁴ draw alike.
//!
//! **Sphere** ([`draw_sphere`]): the shape sphere as the mass-weighted equirectangular map: `θ` across, 0 to 360°, `φ`
//! down, 0 to 180°, `L⁺` of equal masses at the top, the collinear configurations on the equator (dashed), the binary
//! collisions on it at the angles the masses give ([`engine::inspector::canonical::landmarks`]), and the IC at its
//! signed `n̂`. Both halves are drawn alike: the lower half is the clockwise configurations, each its own system, not a
//! mirror image of the upper one. Don't shade it, label it folded or map `|n₃|`: that would pin the shape to the upper
//! half and hide the mirror twin the sphere exists to show.
//!
//! **Ghost the gauge transform** ([`draw_gauge_ghost`]): the dragged IC stepped through translate, boost, rotate and
//! scale ([`Gauge`]), at a fraction of a step or frozen after one, with the representative's own places faint. **The
//! round-trip ghost** ([`draw_round_trip`]): the decode of the IC's latent point, pushed back through the inverse of
//! those steps, as a diamond on each of pane 1's bodies, with its error.

use eframe::egui::{vec2, Align2, Color32, FontId, Pos2, Rect, Shape, Stroke, Ui};
use engine::contract::display;
use engine::inspector::canonical::{Canonical, Gauge, Ghost, Hopf, STAGES};
use engine::inspector::ic_edit::PlainIc;

use crate::explore::trajectory::{unwrapped_point, BODY_COLOURS};
use crate::widgets::body_canvas::{disc_radii, draw_com, draw_disc, draw_figure, Canvas, Frame};

/// The stamp of the pinned quantity, `√I`, to three places.
pub fn stamp(inertia: f64) -> String {
    format!("√I = {:.3}  (I = |ρ̃|²+|λ̃|²)", libm::sqrt(inertia.max(0.0)))
}

/// The ghost's step shown at `clock` seconds, a step a second then a second held on the representative: the stage
/// reached and the fraction of the next, `(4, 0)` at the end.
pub fn stage_at(clock: f64) -> (usize, f64) {
    let c = clock.rem_euclid(HOLD_END).min(4.0);
    if c >= 4.0 {
        return (4, 0.0);
    }
    (c.floor() as usize, c.fract())
}

/// The seconds one run of the ghost lasts: four steps and a second held.
pub const HOLD_END: f64 = 5.0;

/// What the ghost says of the state it shows: the step under way, or the one just done.
pub fn stage_label(stage: usize, fraction: f64) -> String {
    match (stage, fraction > 0.0) {
        (0, false) => "the dragged IC".to_owned(),
        (k, false) => format!("after step {k}: {}", STAGES[k - 1]),
        (k, true) => format!("step {}: {}", k + 1, STAGES[k]),
    }
}

/// [`stage_label`] for a narrow pane: "2 boost", with "…" while it is under way.
pub fn stage_label_short(stage: usize, fraction: f64) -> String {
    match (stage, fraction > 0.0) {
        (0, false) => "the dragged IC".to_owned(),
        (k, false) => format!("{k} {}", STAGES[k - 1]),
        (k, true) => format!("{} {}…", k + 1, STAGES[k]),
    }
}

/// The longest momentum arrow on pane 2, as a share of the fitted half-extent: longer than pane 1's, since the
/// representative is drawn small (its positions fill half the pane) and its arrows are what the pane is for.
pub const MOMENTUM_REACH: f64 = 1.2;

/// The canvas of the representative in `rect`: centred on the origin, the positions' reach a little over the half-extent
/// and the longest momentum arrow [`MOMENTUM_REACH`] of it.
pub fn canvas_of(rect: Rect, rep: &PlainIc) -> Canvas {
    let reach = rep.r.iter().flatten().fold(0.0f64, |a, x| a.max(x.abs()));
    let half = (1.1 * reach).max(f64::MIN_POSITIVE);
    let longest = (0..3)
        .map(|k| {
            let p = rep.momentum(k);
            libm::hypot(p[0], p[1])
        })
        .fold(0.0, f64::max);
    Canvas {
        rect,
        frame: Frame {
            centre: [0.0, 0.0],
            half,
            // No handle to find on this pane: the longest arrow is the reach however small the momenta are.
            arrow: MOMENTUM_REACH * half / longest.max(f64::MIN_POSITIVE),
        },
    }
}

/// Whether `rect` is too narrow for the long captions: the Inspector's panes are a third of a window each, so the
/// full wording is for a pane given more room (a look choice).
pub fn narrow(rect: Rect) -> bool {
    rect.width() < NARROW
}

/// The width under which a pane is [`narrow`], in points.
pub const NARROW: f32 = 220.0;

/// The discs' share of their size on pane 1 for a pane `rect`: a third of a window's width is little room for three
/// discs of 11 points, so a small pane draws them smaller (a look choice).
pub fn disc_scale(rect: Rect) -> f32 {
    (rect.width() / 260.0).clamp(0.5, 1.0)
}

/// `rect` below the caption's two lines, where the figure is fitted: the caption does not run over the bodies.
pub fn under_caption(rect: Rect) -> Rect {
    Rect::from_min_max(rect.min + vec2(0.0, CAPTION_H), rect.max)
}

/// The height the caption takes at the top of a pane, in points.
pub const CAPTION_H: f32 = 26.0;

/// The lines of small text at a pane's top left.
fn caption(ui: &Ui, rect: Rect, lines: &[String]) {
    let painter = ui.painter_at(rect);
    let colour = ui.visuals().weak_text_color();
    for (i, line) in lines.iter().enumerate() {
        painter.text(
            rect.left_top() + vec2(6.0, 4.0 + 11.0 * i as f32),
            Align2::LEFT_TOP,
            line,
            FontId::monospace(9.0),
            colour,
        );
    }
}

/// The momentum label of body `k`, "p₁".
fn momentum_name(k: usize) -> String {
    format!("p{}", display::body_numbers()[k])
}

/// Draws the representative `rep` on `rect` as bodies with momentum arrows, the stamp and the pinned `ρ̃` axis.
pub fn draw_bodies(ui: &Ui, rect: Rect, rep: &Canonical) {
    let painter = ui.painter_at(rect);
    let weak = ui.visuals().weak_text_color();
    let canvas = canvas_of(under_caption(rect), &rep.ic);
    let origin = canvas.to([0.0, 0.0]);
    // `ρ̃` is pinned to +x: a dashed ray from the origin to the pane's edge.
    let end = Pos2::new(rect.right() - 4.0, origin.y);
    painter.add(Shape::dashed_line(
        &[origin, end],
        Stroke::new(1.0, weak.gamma_multiply(0.6)),
        3.0,
        3.0,
    ));
    painter.text(
        end - vec2(0.0, 3.0),
        Align2::RIGHT_BOTTOM,
        "ρ̃ ▸ +x",
        FontId::monospace(9.0),
        weak,
    );
    draw_figure(&painter, &canvas, rep.ic.m, &rep.ic.r, weak);
    let radii = disc_radii(rep.ic.m).map(|r| r * disc_scale(rect));
    for (k, colour) in BODY_COLOURS.iter().enumerate() {
        let at = canvas.to(rep.ic.r[k]);
        let p = rep.ic.momentum(k);
        let tip = canvas.reach(rep.ic.r[k], p);
        painter.arrow(at, tip - at, Stroke::new(1.5, *colour));
        painter.text(
            tip,
            Align2::LEFT_BOTTOM,
            momentum_name(k),
            FontId::monospace(9.0),
            *colour,
        );
        draw_disc(&painter, at, radii[k], *colour, k);
    }
    let short = narrow(rect);
    let lines = vec![
        if short {
            format!("√I = {:.3}", libm::sqrt(rep.ic.inertia().max(0.0)))
        } else {
            stamp(rep.ic.inertia())
        },
        if short {
            "arrows: momenta p".to_owned()
        } else {
            "arrows: momenta p = m·v, the chart's Jacobi q".to_owned()
        },
    ];
    caption(ui, rect, &lines);
    if !short {
        painter.text(
            rect.left_bottom() + vec2(6.0, -4.0),
            Align2::LEFT_BOTTOM,
            format!(
                "q  ρ ({:+.2}, {:+.2})  λ ({:+.2}, {:+.2})",
                rep.p_rho[0], rep.p_rho[1], rep.p_lambda[0], rep.p_lambda[1]
            ),
            FontId::monospace(9.0),
            weak,
        );
    }
}

/// The equirectangular map's box inside a pane, and the places on it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SphereMap {
    /// The map: `θ` from its left edge to its right, `φ` from its top to its bottom.
    pub area: Rect,
}

impl SphereMap {
    /// The map in `rect`, leaving room for the tick labels on the left and below and the caption above.
    pub fn new(rect: Rect) -> Self {
        Self {
            area: Rect::from_min_max(
                rect.min + vec2(34.0, CAPTION_H + 4.0),
                rect.max - vec2(8.0, 22.0),
            ),
        }
    }

    /// Where the point `h` is: `θ` across, `φ` down.
    pub fn at(&self, h: &Hopf) -> Pos2 {
        unwrapped_point(self.area, [h.theta, h.phi])
    }

    /// Where a landmark is: as [`SphereMap::at`], but a pole, which has every `θ`, in the middle of its edge.
    pub fn landmark(&self, h: &Hopf) -> Pos2 {
        let pole = h.phi < 1e-6 || h.phi > std::f64::consts::PI - 1e-6;
        if pole {
            unwrapped_point(self.area, [std::f64::consts::PI, h.phi])
        } else {
            self.at(h)
        }
    }
}

/// Draws the shape sphere of `ic` as the equirectangular map on `rect` (the module's note).
pub fn draw_sphere(ui: &Ui, rect: Rect, ic: &PlainIc) {
    let painter = ui.painter_at(rect);
    let weak = ui.visuals().weak_text_color();
    let ink = ui.visuals().text_color();
    let map = SphereMap::new(rect);
    let area = map.area;
    let font = FontId::monospace(8.0);
    let grid = Stroke::new(1.0, weak.gamma_multiply(0.25));
    painter.rect_stroke(area, 0.0, Stroke::new(1.0, weak), egui_inside());
    for d in (0..=360).step_by(if narrow(rect) { 120 } else { 60 }) {
        let x = area.left() + area.width() * d as f32 / 360.0;
        painter.line_segment(
            [Pos2::new(x, area.top()), Pos2::new(x, area.bottom())],
            grid,
        );
        painter.text(
            Pos2::new(x, area.bottom() + 3.0),
            Align2::CENTER_TOP,
            format!("{d}°"),
            font.clone(),
            weak,
        );
    }
    for d in (0..=180).step_by(if narrow(rect) { 90 } else { 30 }) {
        let y = area.top() + area.height() * d as f32 / 180.0;
        painter.line_segment(
            [Pos2::new(area.left(), y), Pos2::new(area.right(), y)],
            grid,
        );
        painter.text(
            Pos2::new(area.left() - 3.0, y),
            Align2::RIGHT_CENTER,
            format!("{d}°"),
            font.clone(),
            weak,
        );
    }
    painter.text(
        Pos2::new(area.center().x, rect.bottom() - 2.0),
        Align2::CENTER_BOTTOM,
        "θ  azimuth",
        font.clone(),
        ink,
    );
    painter.text(
        Pos2::new(rect.left() + 2.0, area.center().y),
        Align2::LEFT_CENTER,
        "φ",
        font.clone(),
        ink,
    );
    let equator = area.center().y;
    painter.add(Shape::dashed_line(
        &[
            Pos2::new(area.left(), equator),
            Pos2::new(area.right(), equator),
        ],
        Stroke::new(1.0, weak),
        4.0,
        3.0,
    ));
    if !narrow(rect) {
        painter.text(
            Pos2::new(area.right() - 2.0, equator - 2.0),
            Align2::RIGHT_BOTTOM,
            "collinear (equator)",
            font.clone(),
            weak,
        );
    }
    if let Some(l) = engine::inspector::canonical::landmarks(ic.m) {
        for (name, h) in [("L⁺", &l.l_plus), ("L⁻", &l.l_minus)] {
            let at = map.landmark(h);
            painter.circle_stroke(at, 4.0, Stroke::new(1.0, ink));
            let below = h.phi > std::f64::consts::FRAC_PI_2;
            painter.text(
                at + vec2(6.0, if below { -2.0 } else { 2.0 }),
                if below {
                    Align2::LEFT_BOTTOM
                } else {
                    Align2::LEFT_TOP
                },
                name,
                font.clone(),
                ink,
            );
        }
        for (k, h) in l.bc.iter().enumerate() {
            let at = map.at(h);
            painter.circle_filled(at, 3.5, BODY_COLOURS[k]);
            // Alternate above and below the equator so neighbouring labels do not run together.
            let above = k == 1;
            painter.text(
                at + vec2(0.0, if above { -5.0 } else { 5.0 }),
                if above {
                    Align2::CENTER_BOTTOM
                } else {
                    Align2::CENTER_TOP
                },
                format!("BC {}", display::pair_name(k as u32).unwrap_or("")),
                font.clone(),
                BODY_COLOURS[k],
            );
        }
    }
    let mut lines = if narrow(rect) {
        vec!["shape sphere".to_owned()]
    } else {
        vec!["shape sphere · mass-weighted n · signed".to_owned()]
    };
    if let Some(h) = engine::inspector::canonical::hopf(ic.m, ic.r) {
        let at = map.at(&h);
        let guide = Stroke::new(1.0, ui.visuals().hyperlink_color.gamma_multiply(0.6));
        painter.add(Shape::dashed_line(
            &[at, Pos2::new(at.x, area.bottom())],
            guide,
            2.0,
            3.0,
        ));
        painter.add(Shape::dashed_line(
            &[at, Pos2::new(area.left(), at.y)],
            guide,
            2.0,
            3.0,
        ));
        painter.circle_filled(at, 5.0, ui.visuals().hyperlink_color);
        painter.circle_stroke(at, 5.0, Stroke::new(1.0, Color32::WHITE));
        lines.push(format!(
            "IC  θ {:.0}°  φ {:.0}°",
            h.theta.to_degrees(),
            h.phi.to_degrees()
        ));
    }
    caption(ui, rect, &lines);
}

/// `StrokeKind::Inside`, the map's outline.
fn egui_inside() -> eframe::egui::StrokeKind {
    eframe::egui::StrokeKind::Inside
}

/// Draws the gauge transform of `gauge` at `stage` and `fraction` of the next step on `rect`: the dragged IC carried
/// through translate, boost, rotate and scale, with the origin marked and the representative's own places faint. The
/// frame fits the state shown and the origin, so a translation shows as the figure reaching the origin; the arrows
/// are velocities in units of the state's own speed (`I^{−1/4}`), so the boost's removal shows as the centre of mass's
/// arrow shrinking.
pub fn draw_gauge_ghost(
    ui: &Ui,
    rect: Rect,
    gauge: &Gauge,
    rep: &Canonical,
    (stage, fraction): (usize, f64),
) {
    let painter = ui.painter_at(rect);
    let weak = ui.visuals().weak_text_color();
    let now = gauge.at(stage, fraction);
    let mut points = now.r.to_vec();
    points.push([0.0, 0.0]);
    let mut frame = Frame::fit_points(&points, &[]);
    // `fit_points` has no vectors: the arrow is a share of the half-extent per unit of the state's own speed.
    frame.arrow = 0.35 * frame.half / now.speed_unit();
    let canvas = Canvas {
        rect: under_caption(rect),
        frame,
    };
    let origin = canvas.to([0.0, 0.0]);
    painter.circle_stroke(origin, 3.0, Stroke::new(1.0, weak));
    painter.text(
        origin + vec2(5.0, -5.0),
        Align2::LEFT_BOTTOM,
        "origin",
        FontId::monospace(8.0),
        weak,
    );
    for (k, colour) in BODY_COLOURS.iter().enumerate() {
        painter.circle_stroke(
            canvas.to(rep.ic.r[k]),
            8.0,
            Stroke::new(1.0, colour.gamma_multiply(GHOST_ALPHA)),
        );
    }
    draw_figure(&painter, &canvas, now.m, &now.r, weak);
    let boost = now.v_com();
    let com = now.centre();
    if libm::hypot(boost[0], boost[1]) > 1e-9 * now.speed_unit() {
        let (a, b) = (canvas.to(com), canvas.reach(com, boost));
        painter.arrow(a, b - a, Stroke::new(2.0, weak));
        painter.text(
            b,
            Align2::LEFT_BOTTOM,
            "v_COM",
            FontId::monospace(9.0),
            weak,
        );
    }
    let radii = disc_radii(now.m).map(|r| r * disc_scale(rect));
    for (k, colour) in BODY_COLOURS.iter().enumerate() {
        let at = canvas.to(now.r[k]);
        let tip = canvas.reach(now.r[k], now.v[k]);
        painter.arrow(at, tip - at, Stroke::new(1.5, *colour));
        draw_disc(&painter, at, radii[k], *colour, k);
    }
    draw_com(&painter, canvas.to(com), weak);
    caption(
        ui,
        rect,
        &[
            if narrow(rect) {
                stage_label_short(stage, fraction)
            } else {
                format!(
                    "gauge {}/4 · {}",
                    stage + usize::from(fraction > 0.0),
                    stage_label(stage, fraction)
                )
            },
            if narrow(rect) {
                format!("√I = {:.3}", libm::sqrt(now.inertia().max(0.0)))
            } else {
                stamp(now.inertia())
            },
        ],
    );
}

/// The ghost's opacity: a look choice.
pub const GHOST_ALPHA: f32 = 0.45;

/// Draws the round-trip ghost on pane 1's `canvas`: a diamond on each body where `decode(z)`, pushed back through `g⁻¹`,
/// puts it, and the error, in the pane's bottom left.
pub fn draw_round_trip(ui: &Ui, canvas: &Canvas, ghost: &Ghost) {
    let painter = ui.painter_at(canvas.rect);
    let ink = ui.visuals().text_color();
    // A diamond, not a cross: the ghost sits on its body to the round trip's accuracy, and a cross would strike out the
    // body's number.
    for r in ghost.r {
        let at = canvas.to(r);
        let reach = 8.0;
        let corners = [
            at + vec2(0.0, -reach),
            at + vec2(reach, 0.0),
            at + vec2(0.0, reach),
            at + vec2(-reach, 0.0),
        ];
        painter.add(Shape::closed_line(corners.to_vec(), Stroke::new(1.0, ink)));
    }
    painter.text(
        canvas.rect.left_bottom() + vec2(6.0, -4.0),
        Align2::LEFT_BOTTOM,
        format!("◇ round trip {:.1e}", ghost.error),
        FontId::monospace(9.0),
        ui.visuals().weak_text_color(),
    );
}
