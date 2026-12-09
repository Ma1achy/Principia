//! Pane 1 of the Inspector: the IC on the physical canvas, editable (render_gui_spec §G8, pane 1; trajectory_viewing §4).
//!
//! The IC is [`PlainIc`], the three bodies as plain `(m, r, v)`; the pane draws it and edits it, and the edits reach the
//! engine as the latent point `z` its encode returns ([`PlainIc::latent`]), so what the canonical pane shows is what
//! encode saw.
//!
//! **The canvas.** Positions are fitted into the pane's square ([`Frame::fit`]), whatever their scale; the arrows are
//! drawn at one length per unit of velocity ([`Frame::arrow`]), chosen so the fastest body's arrow is 0.7 of the fitted
//! half-extent. A drag freezes the frame ([`Edit::frozen`]), so the figure does not rescale under the pointer, and
//! lets it re-fit when the pointer is released. The gauge buttons' transform ([`Canvas::gauge`]) is applied on top, to
//! the drawing only, and every drag is mapped back through it ([`Canvas::from`]).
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
    self, vec2, Align2, Area, Color32, FontId, Frame as UiFrame, Id, Order, Pos2, Rect, Sense,
    Stroke, Ui,
};
use engine::contract::display;
use engine::contract::sample::Sample;
use engine::inspector::ic_edit::PlainIc;

use crate::explore::trajectory::{fit, on_square, BODY_COLOURS};

/// The largest body's disc radius, in points.
pub const DISC_MAX: f32 = 11.0;
/// The smallest a disc is drawn, so a body 10⁵ times lighter than the heaviest is still there to grab.
pub const DISC_MIN: f32 = 3.0;
/// A velocity handle's radius, in points.
pub const HANDLE: f32 = 5.0;
/// The share of the pane's half-width the fitted positions fill: the rest holds the arrows and the discs.
pub const FILL: f64 = 0.5;
/// The longest arrow, as a share of the fitted half-extent.
pub const ARROW_REACH: f64 = 0.7;

/// The discs' radii, in points, for the masses `m`: `∝ ∛m`, the largest [`DISC_MAX`], none under [`DISC_MIN`] (the
/// floor leaves the ratio alone until two masses are over `(DISC_MAX / DISC_MIN)³ ≈ 49` apart).
pub fn disc_radii(m: [f64; 3]) -> [f32; 3] {
    let top = m.iter().copied().fold(f64::MIN_POSITIVE, f64::max);
    m.map(|m| ((DISC_MAX as f64 * libm::cbrt((m / top).max(0.0))) as f32).max(DISC_MIN))
}

/// What of the pane scales with the IC: where its positions sit and how long its arrows are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    /// The world point at the pane's centre.
    pub centre: [f64; 2],
    /// The world half-extent of the fitted square.
    pub half: f64,
    /// World length of an arrow per unit of velocity.
    pub arrow: f64,
}

impl Frame {
    /// The frame that fits `ic`'s positions (a square about their bounds, a little larger; the unit square about a lone
    /// point) with the fastest arrow [`ARROW_REACH`] of its half-extent. A body at rest everywhere has the arrows of
    /// the speed the three would orbit at in the canonical gauge, `Σm = 1`, `I = 1`, so a handle is still there to
    /// pull.
    pub fn fit(ic: &PlainIc) -> Self {
        let [x0, y0, x1, y1] = fit(&[ic.r.to_vec()]);
        let half = (x1 - x0) / 2.0;
        let speed =
            ic.v.iter()
                .map(|v| libm::hypot(v[0], v[1]))
                .fold(0.0, f64::max);
        let v_ref = (1.0 / (2.0 * half)).sqrt();
        Self {
            centre: [(x0 + x1) / 2.0, (y0 + y1) / 2.0],
            half,
            arrow: ARROW_REACH * half / speed.max(v_ref),
        }
    }
}

/// The pane's map between the world and its square `rect` under the gauge transform `gauge`, `(rotation in degrees,
/// scale, boost)` (as [`State::gauge`](super::State::gauge)): fit to `[−1, 1]²`, turned, scaled by [`FILL`] × the scale
/// and shifted along `x` by the boost.
#[derive(Clone, Copy, Debug)]
pub struct Canvas {
    /// The pane.
    pub rect: Rect,
    /// The fit.
    pub frame: Frame,
    /// The gauge buttons' transform of the drawing.
    pub gauge: (f64, f64, f64),
}

impl Canvas {
    /// The canvas fitted to `ic`: the frame [`Frame::fit`] finds, in `rect` under `gauge`.
    pub fn fitted(rect: Rect, ic: &PlainIc, gauge: (f64, f64, f64)) -> Self {
        Self {
            rect,
            frame: Frame::fit(ic),
            gauge,
        }
    }

    /// Where the world point `p` is drawn.
    pub fn to(&self, p: [f64; 2]) -> Pos2 {
        let (sa, ca) = libm::sincos(self.gauge.0.to_radians());
        let x = (p[0] - self.frame.centre[0]) / self.frame.half;
        let y = (p[1] - self.frame.centre[1]) / self.frame.half;
        let (x, y) = (x * ca - y * sa, x * sa + y * ca);
        let k = FILL * self.gauge.1;
        on_square(self.rect, [x * k + self.gauge.2, y * k])
    }

    /// The world point drawn at `at`: [`Canvas::to`] undone.
    pub fn from(&self, at: Pos2) -> [f64; 2] {
        let r = (self.rect.width().min(self.rect.height()) / 2.0) as f64;
        let c = self.rect.center();
        let k = FILL * self.gauge.1;
        let x = ((at.x - c.x) as f64 / r - self.gauge.2) / k;
        let y = (-(at.y - c.y) as f64 / r) / k;
        let (sa, ca) = libm::sincos(self.gauge.0.to_radians());
        let (x, y) = (x * ca + y * sa, -x * sa + y * ca);
        [
            self.frame.centre[0] + x * self.frame.half,
            self.frame.centre[1] + y * self.frame.half,
        ]
    }

    /// Where body `k`'s velocity handle is: its arrow's tip, `r + arrow · v`.
    pub fn tip(&self, ic: &PlainIc, k: usize) -> Pos2 {
        self.to([0, 1].map(|c| ic.r[k][c] + self.frame.arrow * ic.v[k][c]))
    }
}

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

/// Applies `change` to `ic`. A non-finite value, a mass not above 0 or a distance below 0 is refused: `ic` is left as
/// it was and `false` returned.
pub fn apply(ic: &mut PlainIc, change: Change) -> bool {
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
    let starts: Option<Vec<[f64; 2]>> = sample.bodies.iter().map(|b| b.first().copied()).collect();
    let Some(starts) = starts.and_then(|s| <[[f64; 2]; 3]>::try_from(s).ok()) else {
        return [None; 3];
    };
    let (a, b) = similarity(starts, ic.r);
    std::array::from_fn(|k| {
        sample.bodies[k].get(i).map(|p| {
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
    let starts = [0, 1, 2].map(|k| canvas.to(ic.r[k]));
    for k in 0..3 {
        painter.line_segment([starts[k], starts[(k + 1) % 3]], Stroke::new(1.0, weak));
    }
    let boost = ic.v_com();
    let reach = |p: [f64; 2], v: [f64; 2]| {
        canvas.to([
            p[0] + canvas.frame.arrow * v[0],
            p[1] + canvas.frame.arrow * v[1],
        ])
    };
    let centre = ic.centre();
    let c = canvas.to(centre);
    let cross = 4.0;
    painter.line_segment(
        [c - vec2(cross, 0.0), c + vec2(cross, 0.0)],
        Stroke::new(1.0, weak),
    );
    painter.line_segment(
        [c - vec2(0.0, cross), c + vec2(0.0, cross)],
        Stroke::new(1.0, weak),
    );
    let v_com_tip = reach(centre, boost);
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
        let a = starts[k];
        let removed = reach(ic.r[k], boost);
        let tip = canvas.tip(ic, k);
        painter.line_segment([a, removed], Stroke::new(1.0, weak));
        painter.arrow(removed, tip - removed, Stroke::new(1.5, *colour));
        painter.circle_stroke(tip, HANDLE, Stroke::new(1.0, *colour));
        painter.circle_filled(a, radii[k], *colour);
        painter.text(
            a,
            Align2::CENTER_CENTER,
            display::body_numbers()[k],
            FontId::monospace(9.0),
            Color32::BLACK,
        );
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
            Grab::Handle(k) => (canvas.tip(ic, k), HANDLE + 2.0),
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
