//! Pane 1 of the Inspector: the IC on the physical canvas, editable (render_gui_spec §G8, pane 1; trajectory_viewing §4).
//!
//! The IC is [`PlainIc`], the three bodies as plain `(m, r, v)`; the pane draws it and edits it, and the edits reach the
//! engine as the latent point `z` its encode returns ([`PlainIc::latent`]), so what the canonical pane shows is what
//! encode saw.
//!
//! **The canvas.** Positions are fitted into the pane's square ([`Frame::fit`]), whatever their scale; the arrows are
//! drawn at one length per unit of velocity ([`Frame::arrow`]), chosen so the fastest body's arrow is 0.7 of the fitted
//! half-extent. A drag freezes the frame ([`Edit::frozen`]), so the figure does not rescale under the pointer, and
//! lets it re-fit when the pointer is released. The figure's triangle, Jacobi frame, vertex angles and centre of mass
//! are the shared body canvas's ([`crate::widgets::body_canvas`]), the same as pane 2's.
//!
//! **The centre-of-mass frame is always on.** Each body's arrow is its velocity as the removed boost plus its
//! centre-of-mass-frame residual: a thin grey segment of `v_com` from the body, then the residual in the body's colour
//! to the handle at the tip, which is where dragging edits `v` (a velocity-only canvas: there is no momentum mode). The
//! centre of mass is a cross; where there is net momentum its own vector `v_com` leaves the cross. Dragging a body
//! moves its position; dragging a handle sets its velocity; a right-click on a body opens its popover.
//!
//! **Disc radius** is the cube root of the mass ([`disc_radii`]): the largest body's disc is [`DISC_MAX`] points
//! across, the others scaled by `∛(m / m_max)`.

use eframe::egui::{
    self, vec2, Align2, Area, FontId, Frame as UiFrame, Id, Order, Pos2, Rect, Sense, Stroke, Ui,
};
use engine::contract::display;
use engine::contract::sample::Sample;
use engine::inspector::ic_edit::PlainIc;

use crate::explore::trajectory::BODY_COLOURS;
pub use crate::widgets::body_canvas::{disc_radii, Canvas, Frame, DISC_MAX, DISC_MIN};
use crate::widgets::body_canvas::{draw_disc, draw_figure};

/// The frame that fits `ic`'s positions with its velocities as the arrows ([`Frame::fit`]).
pub fn frame_of(ic: &PlainIc) -> Frame {
    Frame::fit(&ic.r, &ic.v)
}

/// The canvas fitted to `ic` in `rect`.
pub fn canvas_of(rect: Rect, ic: &PlainIc) -> Canvas {
    Canvas {
        rect,
        frame: frame_of(ic),
    }
}

/// Where body `k`'s velocity handle is: its arrow's tip, `r + arrow · v`.
pub fn tip(canvas: &Canvas, ic: &PlainIc, k: usize) -> Pos2 {
    canvas.reach(ic.r[k], ic.v[k])
}

/// The handle's radius, in points.
pub const HANDLE: f32 = 5.0;

/// An edit of the IC, from a drag or the popover.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    /// Body `k`'s mass, in any unit.
    Mass(usize, f64),
    /// Body `k`'s position.
    Position(usize, [f64; 2]),
    /// Body `k`'s velocity, as drawn: the boost plus the residual.
    Velocity(usize, [f64; 2]),
    /// Body `k`'s momentum in the centre-of-mass frame, `m(v − v_com)`; the velocity follows, the others' held.
    Momentum(usize, [f64; 2]),
    /// The distance between bodies `j` and `k`: body `k` moves along the line from `j`.
    Distance(usize, usize, f64),
}

/// Applies `change` to `ic`, through the constructor's entry (`engine::ic_record::enter`), so a −0 is held as +0. A
/// non-finite value, a mass not above 0 or a distance below 0 is refused: `ic` is left as it was and `false` returned.
pub fn apply(ic: &mut PlainIc, change: Change) -> bool {
    let mut next = *ic;
    if !change_raw(&mut next, change) {
        return false;
    }
    match engine::ic_record::enter(&next) {
        Ok(entered) => {
            *ic = entered;
            true
        }
        Err(_) => false,
    }
}

/// [`apply`]'s change, before the entry.
fn change_raw(ic: &mut PlainIc, change: Change) -> bool {
    let finite = |v: &[f64]| v.iter().all(|x| x.is_finite());
    match change {
        Change::Mass(k, m) if m.is_finite() && m > 0.0 => ic.m[k] = m,
        Change::Position(k, r) if finite(&r) => ic.r[k] = r,
        Change::Velocity(k, v) if finite(&v) => ic.v[k] = v,
        Change::Momentum(k, p) if finite(&p) => {
            // The residual is `p / m`; the boost is the others' and this one's together, so moving this body's
            // momentum moves the boost too. Solve for the lab velocity `v` with `m(v − v_com(v)) = p`:
            // `v_com = (S + m v) / M` with `S` the others' `Σ mv`, so `v (1 − m/M) = p/m + S/M`.
            let (m, big) = (ic.m[k], ic.total_mass());
            let rest: [f64; 2] = std::array::from_fn(|c| {
                (0..3)
                    .filter(|&j| j != k)
                    .map(|j| ic.m[j] * ic.v[j][c])
                    .sum()
            });
            let scale = 1.0 - m / big;
            if scale > 0.0 {
                ic.v[k] = std::array::from_fn(|c| (p[c] / m + rest[c] / big) / scale);
            }
        }
        Change::Distance(j, k, d) if d.is_finite() && d >= 0.0 && j != k => {
            let along = [ic.r[k][0] - ic.r[j][0], ic.r[k][1] - ic.r[j][1]];
            let len = libm::hypot(along[0], along[1]);
            let unit = if len > 0.0 {
                [along[0] / len, along[1] / len]
            } else {
                [1.0, 0.0]
            };
            ic.r[k] = [ic.r[j][0] + d * unit[0], ic.r[j][1] + d * unit[1]];
        }
        _ => return false,
    }
    true
}

/// The popover's rows for body `k`: what it shows, read off `ic` by the same functions the canvas reads.
#[derive(Clone, Debug, PartialEq)]
pub struct Fields {
    /// The mass.
    pub mass: f64,
    /// The position.
    pub position: [f64; 2],
    /// The velocity, as drawn.
    pub velocity: [f64; 2],
    /// The momentum in the centre-of-mass frame.
    pub momentum: [f64; 2],
    /// The distance to each other body, by the other's index, with the pair's name as shown ("1–2").
    pub distances: Vec<(usize, &'static str, f64)>,
    /// The shares of `P`, `L` and `E`.
    pub shares: [f64; 3],
}

impl Fields {
    /// The popover of body `k`.
    pub fn of(ic: &PlainIc, k: usize) -> Self {
        Self {
            mass: ic.m[k],
            position: ic.r[k],
            velocity: ic.v[k],
            momentum: ic.momentum(k),
            distances: (0..3)
                .filter(|&j| j != k)
                .map(|j| {
                    (
                        j,
                        display::pair_name(3 - (j + k) as u32).unwrap_or(""),
                        ic.distance(j, k),
                    )
                })
                .collect(),
            shares: [ic.share_p(k), ic.share_l(k), ic.share_e(k)],
        }
    }
}

/// The pane's interaction state: the popover, the frozen frame under a drag and the pending re-integration.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Edit {
    /// The body whose popover is open.
    pub popover: Option<usize>,
    /// The frame held while a drag is on, so the figure does not rescale under the pointer.
    pub frozen: Option<Frame>,
    /// The IC changed since the engine last integrated it, and the edit is over.
    pub stale: bool,
    /// A popover field has changed and is still being edited.
    pub pending: bool,
}

/// What a pointer on the pane grabbed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Grab {
    /// A body's disc.
    Body(usize),
    /// A body's velocity handle.
    Handle(usize),
}

/// The affine map taking `sample`'s first positions (the canonical gauge) onto `ic`'s, as a rotation-scale `a` and a
/// shift `b`: `e = a·c + b` with points as complex numbers, least squares over the three bodies. The two are one shape
/// up to this similarity (the gauge `encode` removes), so a point of the orbit lands where the pane draws it.
fn similarity(from: [[f64; 2]; 3], to: [[f64; 2]; 3]) -> ([f64; 2], [f64; 2]) {
    let mean = |p: &[[f64; 2]; 3]| [0, 1].map(|c| p.iter().map(|q| q[c]).sum::<f64>() / 3.0);
    let (cf, ct) = (mean(&from), mean(&to));
    let (mut num, mut den) = ([0.0, 0.0], 0.0);
    for (f, t) in from.iter().zip(&to) {
        let (f, t) = ([f[0] - cf[0], f[1] - cf[1]], [t[0] - ct[0], t[1] - ct[1]]);
        // conj(f) · t
        num[0] += f[0] * t[0] + f[1] * t[1];
        num[1] += f[0] * t[1] - f[1] * t[0];
        den += f[0] * f[0] + f[1] * f[1];
    }
    let a = if den > 0.0 {
        [num[0] / den, num[1] / den]
    } else {
        [1.0, 0.0]
    };
    let b = [
        ct[0] - (a[0] * cf[0] - a[1] * cf[1]),
        ct[1] - (a[0] * cf[1] + a[1] * cf[0]),
    ];
    (a, b)
}

/// Where the orbit's bodies are at the playhead's point `i`, in `ic`'s gauge: the sample's paths carried by
/// [`similarity`]. `None` for a body whose path has no point `i`, or an orbit that is not three paths.
pub fn ghosts(ic: &PlainIc, sample: &Sample, i: usize) -> [Option<[f64; 2]>; 3] {
    ghosts_of(ic, &sample.bodies, i)
}

/// [`ghosts`] of the three paths `bodies`, body `k`'s at index `k`.
pub fn ghosts_of(ic: &PlainIc, bodies: &[Vec<[f64; 2]>; 3], i: usize) -> [Option<[f64; 2]>; 3] {
    let starts: Option<Vec<[f64; 2]>> = bodies.iter().map(|b| b.first().copied()).collect();
    let Some(starts) = starts.and_then(|s| <[[f64; 2]; 3]>::try_from(s).ok()) else {
        return [None; 3];
    };
    let (a, b) = similarity(starts, ic.r);
    std::array::from_fn(|k| {
        bodies[k].get(i).map(|p| {
            [
                a[0] * p[0] - a[1] * p[1] + b[0],
                a[0] * p[1] + a[1] * p[0] + b[1],
            ]
        })
    })
}

/// Draws pane 1: the three bodies' discs joined by the triangle, each with its arrow (the boost, then the residual),
/// its number, and a ring at `ghosts`; the centre of mass as a cross, and `v_com` from it where there is net momentum.
pub fn draw(ui: &Ui, canvas: &Canvas, ic: &PlainIc, ghosts: &[Option<[f64; 2]>; 3]) {
    let painter = ui.painter_at(canvas.rect);
    let weak = ui.visuals().weak_text_color();
    draw_figure(&painter, canvas, ic.m, &ic.r, weak);
    let boost = ic.v_com();
    let c = canvas.to(ic.centre());
    let v_com_tip = canvas.reach(ic.centre(), boost);
    if (v_com_tip - c).length() > 1.0 {
        painter.arrow(c, v_com_tip - c, Stroke::new(2.0, weak));
        painter.text(
            v_com_tip,
            Align2::LEFT_BOTTOM,
            "v_COM",
            FontId::monospace(9.0),
            weak,
        );
    }
    let radii = disc_radii(ic.m);
    for (k, colour) in BODY_COLOURS.iter().enumerate() {
        let a = canvas.to(ic.r[k]);
        let removed = canvas.reach(ic.r[k], boost);
        let tip = tip(canvas, ic, k);
        painter.line_segment([a, removed], Stroke::new(1.0, weak));
        painter.arrow(removed, tip - removed, Stroke::new(1.5, *colour));
        painter.circle_stroke(tip, HANDLE, Stroke::new(1.0, *colour));
        draw_disc(&painter, a, radii[k], *colour, k);
        if let Some(g) = ghosts[k] {
            painter.circle_stroke(canvas.to(g), 5.0, Stroke::new(1.0, *colour));
        }
    }
}

/// Reads the pointer on the pane's `canvas`: a drag on a disc moves the body, on a handle sets the velocity, a
/// right-click on a disc opens its popover. Edits `ic`; returns whether it changed. The frame is held while a drag is
/// on, and the IC is marked stale when it ends, for the engine to integrate.
pub fn interact(ui: &Ui, canvas: &Canvas, ic: &mut PlainIc, edit: &mut Edit) -> bool {
    let radii = disc_radii(ic.m);
    let mut changed = false;
    // Handles first, discs after: the later widget is the one under a pointer on both, so a disc is never covered by
    // the tip of a slow body's arrow; the tip is grabbed where it shows beyond the disc, and a body at rest has its
    // velocity set in the popover.
    let grabs = (0..3)
        .map(Grab::Handle)
        .chain((0..3).map(Grab::Body))
        .collect::<Vec<_>>();
    for grab in grabs {
        let (centre, reach) = match grab {
            Grab::Body(k) => (canvas.to(ic.r[k]), radii[k].max(HANDLE) + 2.0),
            Grab::Handle(k) => (tip(canvas, ic, k), HANDLE + 2.0),
        };
        let id = Id::new((
            "inspector pane 1",
            matches!(grab, Grab::Handle(_)),
            match grab {
                Grab::Body(k) | Grab::Handle(k) => k,
            },
        ));
        let response = ui.interact(
            Rect::from_center_size(centre, vec2(2.0 * reach, 2.0 * reach)),
            id,
            Sense::click_and_drag(),
        );
        if response.drag_started() {
            edit.frozen = Some(canvas.frame);
        }
        if let (true, Some(at)) = (response.dragged(), response.interact_pointer_pos()) {
            let held = Canvas {
                frame: edit.frozen.unwrap_or(canvas.frame),
                ..*canvas
            };
            let p = held.from(at);
            changed |= match grab {
                Grab::Body(k) => apply(ic, Change::Position(k, p)),
                Grab::Handle(k) => {
                    let v = [0, 1].map(|c| (p[c] - ic.r[k][c]) / held.frame.arrow);
                    apply(ic, Change::Velocity(k, v))
                }
            };
        }
        if response.drag_stopped() {
            edit.frozen = None;
            edit.stale = true;
        }
        if let (Grab::Body(k), true) = (grab, response.secondary_clicked()) {
            edit.popover = Some(k);
        }
    }
    changed
}

/// The body popover, beside the body it is of: mass, position, velocity and momentum as fields, the distances to the
/// other two bodies as fields, the shares of `P`, `L` and `E` read out; each field edits `ic` through [`apply`], so the
/// canvas drawn from `ic` is the popover's other half. Returns whether it changed `ic`; the × closes it.
pub fn popover(ctx: &egui::Context, canvas: &Canvas, ic: &mut PlainIc, edit: &mut Edit) -> bool {
    let Some(k) = edit.popover else {
        return false;
    };
    let mut changed = false;
    // A field's value reaches the engine when its drag or its typing ends, never while it is going: `computeIC` runs on
    // the UI thread.
    let mut released = false;
    let mut open = true;
    let anchor = canvas.to(ic.r[k]) + vec2(14.0, 0.0);
    Area::new(Id::new("inspector body popover"))
        .order(Order::Foreground)
        .fixed_pos(anchor)
        .show(ctx, |ui| {
            UiFrame::popup(ui.style()).show(ui, |ui| {
                let f = Fields::of(ic, k);
                ui.horizontal(|ui| {
                    ui.colored_label(
                        BODY_COLOURS[k],
                        format!("Body {}", display::body_numbers()[k]),
                    );
                    if ui.small_button("×").clicked() {
                        open = false;
                    }
                });
                let mut row =
                    |ui: &mut Ui, name: &str, values: &[f64], speed: f64| -> Option<Vec<f64>> {
                        let mut next = values.to_vec();
                        let mut moved = false;
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(name).monospace());
                            for v in &mut next {
                                let field = ui.add(egui::DragValue::new(v).speed(speed));
                                moved |= field.changed();
                                released |= field.drag_stopped() || field.lost_focus();
                            }
                        });
                        moved.then_some(next)
                    };
                if let Some(v) = row(ui, "m ", &[f.mass], 0.01) {
                    changed |= apply(ic, Change::Mass(k, v[0]));
                }
                if let Some(v) = row(ui, "r ", &f.position, 0.01) {
                    changed |= apply(ic, Change::Position(k, [v[0], v[1]]));
                }
                if let Some(v) = row(ui, "v ", &f.velocity, 0.01) {
                    changed |= apply(ic, Change::Velocity(k, [v[0], v[1]]));
                }
                if let Some(v) = row(ui, "p ", &f.momentum, 0.01) {
                    changed |= apply(ic, Change::Momentum(k, [v[0], v[1]]));
                }
                for (j, name, d) in &f.distances {
                    if let Some(v) = row(ui, &format!("d {name}"), &[*d], 0.01) {
                        changed |= apply(ic, Change::Distance(*j, k, v[0]));
                    }
                }
                ui.label(
                    egui::RichText::new(format!(
                        "share of P {:.0}%  L {:.0}%  E {:.0}%",
                        100.0 * f.shares[0],
                        100.0 * f.shares[1],
                        100.0 * f.shares[2]
                    ))
                    .monospace()
                    .weak(),
                );
            });
        });
    edit.pending |= changed;
    if released && edit.pending {
        edit.pending = false;
        edit.stale = true;
    }
    if !open {
        edit.popover = None;
        edit.stale |= std::mem::take(&mut edit.pending);
    }
    changed
}
