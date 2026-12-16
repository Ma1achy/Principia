//! The Inspector's one timeline (render_gui_spec §G8; trajectory_viewing §4, "Linked brushing"): one time,
//! `ViewUI.inspector.t_cursor`, read by all three panes, the readouts and the plots. It examines one frozen IC, so it is
//! independent of the survey's playhead: the Explore scrubber's time (the playhead) is another value, never written
//! here, and nothing here reads it. The orbit's times are the march's own, not equally spaced under a regulariser, so
//! a time is placed on the path by its time ([`Orbit::index_at`]), never by its share of the span.
//!
//! What moves the cursor: the scrubber, play, step, the arrows on a pane or the scrubber ([`super::adjust`]), and a
//! hover over pane 2's sphere ([`sphere_hover`]), which jumps it to the orbit's nearest configuration there.

use eframe::egui::{Button, Pos2, Response, RichText, Slider, Stroke, Ui};
use engine::inspector::readouts::Orbit;

use super::pane_canonical::SphereMap;
use super::{State, LISTEN, PLAY, STEP, STEP_BACK, TIMELINE, TIMELINE_SECTION, TIMELINE_TIP};
use crate::keyboard::scopes::ScopeId;
use crate::windows::Keys;

/// The timeline's span, `[0, span]`: the orbit's, 0 with none.
pub fn span(orbit: Option<&Orbit>) -> f64 {
    orbit.map_or(0.0, Orbit::span)
}

/// The one write to the cursor besides the transport: `t` set to `to`, kept on the orbit's span.
pub fn scrub(t: &mut f64, to: f64, orbit: Option<&Orbit>) {
    *t = to.clamp(0.0, span(orbit));
}

/// The time of the orbit's configuration nearest the shape-sphere point `(θ, φ)`, on the equirectangular map, `θ`
/// wrapping; `None` for an empty path.
pub fn jump_to(orbit: &Orbit, [theta, phi]: [f64; 2]) -> Option<f64> {
    let tau = std::f64::consts::TAU;
    orbit
        .shape
        .iter()
        .zip(&orbit.times)
        .map(|(p, t)| {
            let d = (p[0] - theta).rem_euclid(tau);
            let d = d.min(tau - d);
            (d * d + (p[1] - phi) * (p[1] - phi), *t)
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, t)| t)
}

/// The shape-sphere point `(θ, φ)` under `pos` on pane 2's `map`, through its view; `None` off the map.
pub fn sphere_point(map: &SphereMap, pos: Pos2) -> Option<[f64; 2]> {
    map.area.contains(pos).then(|| {
        let (theta, phi) = map.angles(pos);
        [theta, phi]
    })
}

/// A hover over pane 2's sphere, drawn on `map` (`pane` its response): the cursor jumps to the orbit's configuration
/// nearest the point under the pointer, and a ring marks that configuration on the map. Don't place either through the
/// default map: the constructor pans and zooms the drawn one. A press on the pane is the constructor's drag or pan, so
/// it jumps nothing.
pub fn sphere_hover(ui: &Ui, pane: &Response, map: &SphereMap, orbit: &Orbit, t: &mut f64) {
    let held = pane.is_pointer_button_down_on() || pane.dragged();
    if let Some(at) = pane
        .hover_pos()
        .filter(|_| !held)
        .and_then(|p| sphere_point(map, p))
    {
        if let Some(to) = jump_to(orbit, at) {
            scrub(t, to, Some(orbit));
        }
    }
    if let Some(p) = orbit.shape.get(orbit.index_at(*t)) {
        ui.painter_at(map.area).circle_stroke(
            map.at_angles(p[0], p[1]),
            4.0,
            Stroke::new(1.2, ui.visuals().hyperlink_color),
        );
    }
}

/// The timeline's section: the scrubber across the window, then play, step back, step, the time and listen; a click
/// pushes its control's id to `clicked`.
pub fn show(
    ui: &mut Ui,
    keys: &mut Keys<'_>,
    state: &State,
    t: &mut f64,
    clicked: &mut Vec<ScopeId>,
) {
    let orbit = state.orbit.as_ref();
    let span = span(orbit);
    let timeline = ui
        .scope(|ui| {
            let has = orbit.is_some();
            ui.spacing_mut().slider_width = ui.available_width();
            let mut at = *t;
            let scrubbed = ui.add_enabled(
                has,
                Slider::new(&mut at, 0.0..=span.max(f64::MIN_POSITIVE)).show_value(false),
            );
            if scrubbed.changed() {
                scrub(t, at, orbit);
            }
            let scrubbed = scrubbed.on_hover_text(TIMELINE_TIP);
            keys.place(TIMELINE, &scrubbed);
            ui.horizontal(|ui| {
                for (id, label, on) in [
                    // ⏵ and ⏴, a pair the font has both of.
                    (PLAY, if state.playing { "⏸" } else { "⏵" }, state.playing),
                    (STEP_BACK, "⏴ step", false),
                    (STEP, "step ⏵", false),
                ] {
                    let button = ui.add_enabled(has, Button::selectable(on, label));
                    if button.clicked() {
                        clicked.push(id);
                    }
                    keys.place(id, &button);
                }
                ui.label(RichText::new(format!("t {:.2} / {span:.2}", *t)).monospace());
                let listen = ui.add(Button::selectable(state.listen, "listen"));
                if listen.clicked() {
                    clicked.push(LISTEN);
                }
                keys.place(LISTEN, &listen);
            });
        })
        .response;
    keys.place_rect(ui, TIMELINE_SECTION, timeline.rect);
}
