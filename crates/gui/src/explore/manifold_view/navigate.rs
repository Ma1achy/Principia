//! Navigate (render_gui_spec §G2): a "reset" beside its heading (`super::reset`; R-466), the centre `(u, v)` and the
//! zoom in log₂, read against the preset's window, editable by drag or by typing; under them the depth readout, the precision warning and the lock (`depth`, `lock`), and nothing more: no grid of `z₀` values,
//! which repeated the Slice centre sliders (R-457). And the figure's own gestures, which are
//! navigation too: a drag pans, the wheel zooms, and with the Figure scope focused the arrows pan and + / − zoom (§G3).
//! Each is one `SetField`: a pan on `z₀` (`Δz₀ ∈ span(q₁, q₂)`), a zoom on the basis, scaled about the centre, and,
//! locked, about the pin ([`super::about_the_pin`]; chart_decoder_contract Part 4). A primary click with no drag, or
//! P with the pointer over the figure, asks for the sample there to be pinned in the Trajectory panel, which sends no
//! `SetField` (R-453 D1, D6).

use eframe::egui::{self, DragValue, Key, Rect, Response, Sense, Slider, Ui};
use engine::contract::sim_config::Plane;

use super::{
    basis_edit, in_plane, reset::Section, row, row_ui, Out, Panel, Scratch, View, CENTRE_U,
    CENTRE_V, ZOOM,
};
use crate::dispatch::{self, Class};
use crate::keyboard::keymap::{multiplier, Direction};
use crate::keyboard::scopes::{Adjust, Base, StepKind};
use engine::path::leaf::Scale;

/// The width of the zoom's magnification box, in points (a look choice).
pub const ZOOM_BOX_W: f32 = 60.0;
/// A pan, in widths of the view, too small to be one: a pixel is a thousandth of a view at the most.
const NO_PAN: f64 = 1e-6;
/// The zoom, in octaves, a point of wheel scroll gives (a look choice, R-390).
pub const OCTAVES_PER_POINT: f64 = 1.0 / 64.0;
/// The zoom, in octaves, a line of wheel scroll (one notch) gives (a look choice, R-390): an eighth.
pub const OCTAVES_PER_LINE: f64 = 1.0 / 8.0;

/// The zoom, in octaves, the wheel and pinch events among `events` ask for: up and a pinch out zoom in.
pub fn wheel_octaves(events: &[egui::Event]) -> f64 {
    events
        .iter()
        .map(|e| match e {
            egui::Event::MouseWheel { unit, delta, .. } => {
                let per = match unit {
                    egui::MouseWheelUnit::Point => OCTAVES_PER_POINT,
                    egui::MouseWheelUnit::Line => OCTAVES_PER_LINE,
                    egui::MouseWheelUnit::Page => 1.0,
                };
                f64::from(delta.y) * per
            }
            // A pinch (or a trackpad's zoom): the factor the picture grows by.
            egui::Event::Zoom(factor) if *factor > 0.0 => libm::log2(f64::from(*factor)),
            _ => 0.0,
        })
        .sum()
}

/// The magnification `2^zoom`, as the zoom row reads it, `zoom` its reading ([`View::zoom_row`]), so `σ_h / σ`: "× 1.00".
pub fn magnification(zoom: f64) -> String {
    let m = engine::exact::exp2(zoom);
    // Two decimals read nothing below 0.01 or past a few thousand: those go to scientific notation.
    if (0.01..1e4).contains(&m) {
        format!("× {m:.2}")
    } else {
        format!("× {m:.2e}")
    }
}

/// The zoom, in octaves, a typed magnification stands for: "8", "× 8" or "x8.00" is 3. `None` for anything that is not a
/// positive number.
pub fn parse_magnification(text: &str) -> Option<f64> {
    let digits = text.trim().trim_start_matches(['×', 'x', 'X']).trim();
    let m: f64 = digits.parse().ok()?;
    (m.is_finite() && m > 0.0).then(|| engine::exact::log2(m))
}

/// Draws Navigate's own rows in `section`, then the depth readout and the lock under them.
pub fn show(ui: &mut Ui, section: Rect, h: f32, clip: Rect, panel: &mut Panel<'_>) {
    super::header_with_reset(ui, section, h, clip, "", Section::Navigate, panel);
    let plane = panel.snapshot.sim.plane.clone();
    let view = View::read(&panel.snapshot.sim);
    let label_w = super::chart::LABEL_W;
    let mut centre = row_ui(ui, row(section, h, 1));
    centre.add_sized([label_w, h], egui::Label::new("centre u, v"));
    if let Some((u, v)) = in_plane(&plane, &plane.z0) {
        let speed = view.scale / 200.0;
        for (id, value, along) in [(CENTRE_U, u, plane.q1), (CENTRE_V, v, plane.q2)] {
            let mut edited = value;
            // As tall as egui's controls: the rows are never taller than a control and its 2-point gap.
            let field_h = centre.spacing().interact_size.y;
            let field = centre.add_sized(
                [72.0, field_h],
                DragValue::new(&mut edited).speed(speed).max_decimals(6),
            );
            panel.place(id, &field, clip);
            if field.changed() {
                // Along the unit direction: the other coordinate stays where it is. A pan by half the move over the
                // vector's length, the window being `2q` across.
                let step = (edited - value) / super::norm(&along) / 2.0;
                let (ds, dt) = if id == CENTRE_U {
                    (step, 0.0)
                } else {
                    (0.0, step)
                };
                panel.out.edit(
                    dispatch::one(&plane, Class::Pan { ds, dt }),
                    None,
                    panel.scratch,
                );
            }
        }
    }
    let mut zoom_row = row_ui(ui, row(section, h, 2));
    zoom_row.add_sized([label_w, h], egui::Label::new("zoom (log₂)"));
    let window = panel
        .scratch
        .charts
        .active(&panel.snapshot.sim)
        .map_or_else(|| view.window(), |(_, chart)| chart.home().window);
    let mut zoom = view.zoom_row_of(window);
    zoom_row.spacing_mut().slider_width =
        (zoom_row.available_width() - ZOOM_BOX_W - 2.0 * zoom_row.spacing().item_spacing.x)
            .max(40.0);
    let range = view.zoom_row_range_of(window);
    let (slider, field) = zoom_widgets(&mut zoom_row, &mut zoom, range);
    panel.place(ZOOM, &slider.union(field.clone()), clip);
    if slider.changed() || field.changed() {
        let edit = zoom_to(&plane, view, view.with_zoom_row_of(zoom, window));
        panel.out.edit(edit, None, panel.scratch);
    }
    super::depth::show(ui, row(section, h, 3), row(section, h, 4), panel);
    super::lock::show(ui, row(section, h, 5), row(section, h, 6), clip, panel);
}

/// The zoom row's slider and magnification box, both on `zoom`. `range` is the slider's span, the range its handle covers;
/// neither widget clamps to it, so a zoom typed or stepped past it is the zoom asked for. Don't give the box a
/// `.range(..)`: it clamps what is typed.
pub fn zoom_widgets(
    ui: &mut Ui,
    zoom: &mut f64,
    range: std::ops::RangeInclusive<f64>,
) -> (Response, Response) {
    let slider = ui.add(
        Slider::new(zoom, range)
            .show_value(false)
            .clamping(egui::SliderClamping::Never),
    );
    // The magnification box beside the slider reads "× 8.00" and takes "8" or "× 8" typed: the same edit as the slider.
    let field = ui.add_sized(
        [ZOOM_BOX_W, ui.spacing().interact_size.y],
        DragValue::new(zoom)
            .speed(0.02)
            .custom_formatter(|z, _| magnification(z))
            .custom_parser(parse_magnification),
    );
    (slider, field)
}

/// The pan of a drag by `delta` points over a figure `size` points in size: the picture follows the pointer, `t`
/// being Y-up. The drag read as a [`Class::Pan`] of the window's addresses.
pub fn pan(
    plane: &Plane,
    delta: egui::Vec2,
    size: egui::Vec2,
) -> engine::contract::set_field::SetField {
    let ds = -f64::from(delta.x) / f64::from(size.x);
    let dt = f64::from(delta.y) / f64::from(size.y);
    dispatch::one(plane, Class::Pan { ds, dt })
}

/// The zoom by `octaves` about the centre ([`Class::Zoom`]).
pub fn zoom_by(plane: &Plane, octaves: f64) -> engine::contract::set_field::SetField {
    let scale = Scale::Octaves(octaves);
    dispatch::one(plane, Class::Zoom { scale })
}

/// The zoom by `octaves` about the figure point `at = (s, t)` ([`figure_coords`]'s), as one command: the zoom, then the
/// pan that keeps the plane point under `at` where it is. The zoom is the leaf's, and may stop short of what was asked
/// for; the pan is of the zoom it made, so a stopped zoom does not drag the view.
pub fn zoom_at(
    plane: &Plane,
    octaves: f64,
    at: (f64, f64),
) -> Vec<engine::contract::set_field::SetField> {
    use engine::contract::set_field::{Edit, SimField};
    let zoom = zoom_by(plane, octaves);
    let Edit::Sim(SimField::Basis { q1, q2 }) = &zoom.edit else {
        return vec![zoom];
    };
    let after = Plane {
        q1: *q1,
        q2: *q2,
        ..plane.clone()
    };
    // The window narrowed by `k`: its centre moves by the cursor's offset from it, in the new window's widths, times
    // `k - 1`.
    let k = super::norm(&plane.q1) / super::norm(q1);
    if !k.is_finite() || k == 1.0 {
        return vec![zoom];
    }
    let (ds, dt) = ((at.0 - 0.5) * (k - 1.0), (at.1 - 0.5) * (k - 1.0));
    // At the centre, to far less than a pixel, the zoom already keeps the point: one edit, as the keys' zoom is.
    if ds.abs().max(dt.abs()) < NO_PAN {
        return vec![zoom];
    }
    vec![zoom, dispatch::one(&after, Class::Pan { ds, dt })]
}

/// The zoom row's edit from `view`, `plane`'s reading, to the view `to` at the zoom asked for: a zoom by the ratio of
/// their scales `σ′/σ` ([`Class::Zoom`], the factor form, today's bits), so an edit that names only the scale keeps the
/// plane (R-705). A reading with no scale
/// that a finite factor reaches, the `σ = 0` of a basis with no plane above all, has no plane to keep, and takes `to`'s
/// basis.
pub fn zoom_to(plane: &Plane, view: View, to: View) -> engine::contract::set_field::SetField {
    let k = to.scale / view.scale;
    if k.is_normal() {
        dispatch::one(
            plane,
            Class::Zoom {
                scale: Scale::Factor(k),
            },
        )
    } else {
        basis_edit(to.basis())
    }
}

/// The arrows on the focused figure: ← → along `q₁`, ↑ ↓ along `q₂`, by `fraction` of the view's span
/// ([`Class::Pan`]).
pub fn pan_by_keys(
    adjust: &Adjust,
    plane: &Plane,
    fraction: f64,
    scratch: &mut Scratch,
    out: &mut Out,
) {
    let (ds, dt) = match adjust.direction {
        Direction::Left | Direction::Right => (fraction, 0.0),
        Direction::Up | Direction::Down => (0.0, fraction),
    };
    out.edit(dispatch::one(plane, Class::Pan { ds, dt }), None, scratch);
}

/// The figure's point under `pos`, `(s, t)`, `t` Y-up (the coordinate convention's one flip).
pub fn figure_coords(figure: Rect, pos: egui::Pos2) -> (f64, f64) {
    let s = f64::from((pos.x - figure.min.x) / figure.width());
    let t = f64::from((figure.max.y - pos.y) / figure.height());
    (s, t)
}

/// The figure's gestures on its canvas `figure`: drag to pan, the wheel to zoom, K over a point or right-click › lock
/// here to lock there, and, with the Figure scope focused, + / − to zoom and K to lock at the view's centre while the
/// pointer is off the figure. Each point is read in `field`, where the
/// field's `[0, 1]²` is (`crate::layout::Layout::field`), so a pan follows the pointer at the field's scale whatever
/// the canvas's size (R-462 J4). Takes no key while a text field holds the keyboard.
/// Returns the figure point `(s, t)` to pin in the Trajectory panel, if any: a primary click's with no drag past egui's
/// click threshold, or the pointer's when P is pressed over the figure, as K locks, in either keyboard mode (R-453 D1,
/// D6).
pub fn figure(
    ui: &mut Ui,
    figure: Rect,
    field: Rect,
    focused: bool,
    snapshot: &engine::contract::snapshot::Snapshot,
    scratch: &mut Scratch,
    out: &mut Out,
) -> Option<[f64; 2]> {
    // Each gesture reads the plane the frame's sends before it leave ([`Out::now`]), so a key's tilt earlier in the
    // frame and the wheel's zoom here both land.
    let sim = &snapshot.sim;
    let response: Response = ui.interact(
        figure,
        egui::Id::new("figure gestures"),
        Sense::click_and_drag(),
    );
    if response.dragged_by(egui::PointerButton::Primary) {
        let delta = response.drag_delta();
        if delta != egui::Vec2::ZERO {
            out.edit(pan(&out.now(sim).plane, delta, field.size()), None, scratch);
        }
    }
    let typing = ui.ctx().text_edit_focused();
    let mut pin = None;
    if response.clicked_by(egui::PointerButton::Primary) {
        pin = response.interact_pointer_pos();
    }
    if response.hovered() {
        let octaves = ui.input(|i| wheel_octaves(&i.events));
        if octaves != 0.0 {
            let now = out.now(sim);
            // The wheel zooms about the cursor; locked, about the pin.
            match response.hover_pos().filter(|_| !now.lock.locked) {
                Some(pos) => {
                    out.send_command(zoom_at(&now.plane, octaves, figure_coords(field, pos)))
                }
                None => out.edit(zoom_by(&now.plane, octaves), None, scratch),
            }
        }
        if !typing && ui.input(|i| i.key_pressed(Key::P)) {
            pin = response.hover_pos().or(pin);
        }
    }
    if !typing && ui.input(|i| i.key_pressed(Key::K)) {
        // The plan is unclear here; chose the view's centre for K with the pointer off the focused figure, because it is
        // the point the zoom keys zoom about.
        let centre = focused.then(|| field.center());
        if let Some(pos) = response.hover_pos().or(centre) {
            let plane = out.now(sim).plane;
            super::lock::lock_at(&plane, figure_coords(field, pos), scratch, out);
        }
    }
    if response.secondary_clicked() {
        scratch.menu_at = response
            .interact_pointer_pos()
            .map(|p| figure_coords(field, p));
    }
    response.context_menu(|ui| {
        if ui.button(super::lock::LOCK_HERE).clicked() {
            if let Some(at) = scratch.menu_at.take() {
                let plane = out.now(sim).plane;
                super::lock::lock_at(&plane, at, scratch, out);
            }
            ui.close();
        }
    });
    // The figure stays in use under a risen console, so the menu's control is the point it was opened on.
    if let Some((_, t)) = scratch.menu_at {
        let y = field.max.y - field.height() * t as f32;
        let opened_on = Rect::from_min_max(egui::pos2(field.min.x, y), egui::pos2(field.max.x, y));
        super::close_when_reached(&response, opened_on, scratch.console_top);
    }
    if focused && !typing {
        let presses: Vec<(f64, egui::Modifiers)> = ui.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        ..
                    } => match key {
                        // Ctrl with + or − is time's zoom on a time-axis chart (`TimeAxis::zoom_route`), never the plane's.
                        Key::Plus | Key::Equals | Key::Minus
                            if crate::explore::time_mode::is_time_zoom(*modifiers) =>
                        {
                            None
                        }
                        Key::Plus | Key::Equals => Some((1.0, *modifiers)),
                        Key::Minus => Some((-1.0, *modifiers)),
                        _ => None,
                    },
                    _ => None,
                })
                .collect()
        });
        let Base::Log2(base) = StepKind::ZoomLog2.base() else {
            unreachable!("the zoom's base step is in octaves")
        };
        // Each press on the plane the one before it leaves.
        for (sign, modifiers) in presses {
            let edit = zoom_by(&out.now(sim).plane, sign * base * multiplier(modifiers));
            out.edit(edit, None, scratch);
        }
    }
    pin.map(|pos| {
        let (s, t) = figure_coords(field, pos);
        [s, t]
    })
}
