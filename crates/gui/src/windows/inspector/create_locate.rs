//! Create & locate (render_gui_spec §G8; ic_inspector_scratchpad § "Bridges to the main view", § "Degeneracy
//! routing"): where the IC the window holds lands in `z`, its place on the current slice and its distance from it, the
//! route that integrates it, and the four actions.
//!
//! - **Lock the view on it**: one command, `z₀ ← z` and the lock set at `z`, so the view is centred on the IC and
//!   locked there.
//! - **Centre a slice through it**: `z₀ ← z`, the basis kept.
//! - **Mark it in the figure**: a crosshair at `z`'s projection on the current slice (`ViewUI`); a second Mark of the
//!   same `z` takes it off.
//! - **Keep**: the picked sample, or for an edited IC the sample `computeIC` gives at its `z`, added to the kept orbits.
//!
//! The actions act on [`super::State::locate_z`]: the picked pixel's own `z` until pane 1 is edited, then the edited
//! IC's `E(C(x))`. Lock, Mark and an edited IC's Keep need the app (a command of two edits, `ViewUI`'s marks, the engine
//! side's `computeIC`), so they are queued ([`Locate`]) and the app takes them after the frame's windows.

use eframe::egui::{self, Id, LayerId, Order, Pos2, Rect, Stroke, Ui};
use engine::contract::set_field::SetField;
use engine::contract::sim_config::{Latent, Lock, Plane};
use engine::inspector::routing::{Path, Route, Site, TwoPath};

use crate::explore::manifold_view::{chart_coords, lock_edit, z0_edit};

/// An action the app takes after the frame's windows.
#[derive(Clone, Debug, PartialEq)]
pub enum Locate {
    /// Lock the view on `z`: [`lock_command`].
    Lock(Latent),
    /// Mark `z` in the figure, or unmark it.
    Mark(Latent),
    /// Keep the sample `computeIC` gives at `z`.
    Keep(Latent),
}

/// Lock the view on `z`: `z₀ ← z` and the lock set at `z`, one command, so an IC off the slice gets a pixel to anchor.
pub fn lock_command(z: Latent) -> Vec<SetField> {
    vec![
        z0_edit(z),
        lock_edit(Lock {
            locked: true,
            z_locked: z,
        }),
    ]
}

/// Where `z` lands on `plane`: its projection's figure coordinates `(s, t)` and its distance from the slice in `z`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    /// The projection's figure coordinates; `None` where the plane spans nothing.
    pub at: Option<(f64, f64)>,
    /// `‖z − proj(z)‖`, the distance from the slice in latent units.
    pub off_slice: f64,
}

/// Where `z` lands on `plane` ([`Placement`]).
pub fn placement(z: &Latent, plane: &Plane) -> Placement {
    let Some((s, t)) = chart_coords(plane, z) else {
        return Placement {
            at: None,
            off_slice: f64::NAN,
        };
    };
    let (x, y) = (2.0 * s - 1.0, 2.0 * t - 1.0);
    let off = (0..z.len())
        .map(|i| {
            let p = plane.z0[i] + x * plane.q1[i] + y * plane.q2[i];
            (z[i] - p) * (z[i] - p)
        })
        .sum::<f64>()
        .sqrt();
    Placement {
        at: Some((s, t)),
        off_slice: off,
    }
}

/// The marks' radius on the figure, in points.
pub const MARK_R: f32 = 9.0;
/// The marks' colour.
pub const MARK_COLOUR: egui::Color32 = egui::Color32::from_rgb(120, 220, 255);

/// Where the mark of `z` goes on `figure`: its projection on `plane`, where it is in the figure.
pub fn mark_at(z: &Latent, plane: &Plane, figure: Rect) -> Option<Pos2> {
    let (s, t) = chart_coords(plane, z)?;
    let at = egui::pos2(
        figure.min.x + figure.width() * s as f32,
        figure.max.y - figure.height() * t as f32,
    );
    figure.contains(at).then_some(at)
}

/// Draws a mark's crosshair centred on `at`, clipped to `figure`.
pub fn crosshair(ctx: &egui::Context, figure: Rect, at: Pos2) {
    let painter = ctx
        .layer_painter(LayerId::new(Order::Foreground, Id::new("inspector marks")))
        .with_clip_rect(figure);
    let stroke = Stroke::new(1.5, MARK_COLOUR);
    for d in [egui::vec2(1.0, 0.0), egui::vec2(0.0, 1.0)] {
        painter.line_segment([at - d * MARK_R, at - d * 3.0], stroke);
        painter.line_segment([at + d * 3.0, at + d * MARK_R], stroke);
    }
    painter.circle_stroke(at, MARK_R * 0.55, Stroke::new(1.0, MARK_COLOUR));
}

/// The route's rows: `κ_C`, the path, and the two-path check where both ran.
pub fn route_rows(route: Option<&Route>, check: Option<&TwoPath>) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let Some(r) = route else {
        return out;
    };
    let kappa = if r.kappa.is_finite() {
        format!("{:.2e}", r.kappa)
    } else {
        "∞".to_owned()
    };
    out.push(("κ_C".into(), kappa));
    let path = match (r.path, r.site) {
        (Path::ChartEncode, _) => "chart-encode".to_owned(),
        (Path::DirectInject, Some(Site::Rho)) => "direct inject ⚠ ρ → 0".to_owned(),
        (Path::DirectInject, Some(Site::Size)) => "direct inject ⚠ R → 0".to_owned(),
        (Path::DirectInject, None) => "direct inject ⚠ no z".to_owned(),
    };
    out.push(("path".into(), path));
    if let Some(c) = check {
        out.push((
            "‖C(x) − D(E(C(x)))‖".into(),
            format!(
                "{:.2e} {} {:.2e}",
                c.distance,
                if c.agree() { "≤" } else { ">" },
                c.tolerance
            ),
        ));
        out.push((
            "direct inject: fate".into(),
            if c.same_fate { "same" } else { "differs" }.to_owned(),
        ));
        out.push((
            "direct inject: Δt_end".into(),
            format!("{:.3e}", c.t_end_gap),
        ));
    }
    out
}

/// The Create & locate tab's rows for `z` on `plane`: `z`'s eight values, its place on the slice and its distance off it.
pub fn rows(z: Option<&Latent>, plane: &Plane) -> Vec<(String, String)> {
    let Some(z) = z else {
        return vec![("z".into(), "none".into())];
    };
    let mut out: Vec<(String, String)> = z
        .iter()
        .enumerate()
        .map(|(i, v)| (format!("z{}", i + 1), format!("{v:+.6}")))
        .collect();
    let p = placement(z, plane);
    out.push((
        "on the slice (s, t)".into(),
        p.at.map_or("—".to_owned(), |(s, t)| format!("{s:.4} · {t:.4}")),
    ));
    out.push(("off the slice".into(), format!("{:.4e}", p.off_slice)));
    out
}

/// Draws the tab's rows in `ui`.
pub fn show(
    ui: &mut Ui,
    z: Option<&Latent>,
    plane: &Plane,
    route: Option<&Route>,
    check: Option<&TwoPath>,
) {
    let mut all = rows(z, plane);
    all.extend(route_rows(route, check));
    super::grid(ui, "inspector create", &all);
}
