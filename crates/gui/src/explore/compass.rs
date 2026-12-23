//! The compass, the nav cube (render_gui_spec §G2, § "The compass: look and views (R-451, R-452)", §G3, §G4; R-409,
//! R-451): bottom left, under the view controls. The cube `[−1, 1]³` is the chart's frame `(e_a, e_b, e_d)`, Width =
//! chart x on the bottom-left edge, Height = chart y on the left vertical edge and Depth = the slice axis on the
//! bottom-right edge, in units of the slice step's half-range ([`Z0_HALF_RANGE`]). It is drawn as
//! `docs/gui/reference/principia_nav_cube.html` draws its cube, transcribed from the file's code, in the dark theme's
//! colours (R-451): the isometric projection [`Iso`], the twelve edges depth-sorted by `x + z` with the reference's
//! opacity and width laws, and the slice as the true cross-section polygon of the plane with the cube
//! ([`cross_section`]), sorted among the edges by its own depth, Lambert-shaded, with an in-plane grid clipped to it and
//! an outline; the edge labels and corner numbers; and a readout per mode. It has no orbit (R-409).
//!
//! The plane drawn, in both modes, is the decoder's: the normal of `View::basis`'s `(q₁, q₂)` in the cube's frame,
//! through the point of `z₀`'s components on `e_a`, `e_b` and `e_d` over the half-range, unclamped, its offset alone
//! clamped to `±|n|₁` ([`cut`]; R-451 B2). Where `s = 2|q₁ × q₂| / (|q₁|² + |q₂|²) < 10⁻³` ([`DRAW_CUT`], the compass's
//! own cut, R-451 B11) no slice is drawn, the readout says so, and a slice-mode edit is not sent.
//!
//! It has two modes, Tilt (the default) and Slice, with a button for each beside it, which show the current mode; a
//! click on one switches the mode, and touching a slice slider still switches it to Slice and touching a tilt to Tilt
//! (R-409). In tilt mode a drag sets `τ₁` by its horizontal travel and `τ₂` by its vertical, up raising it, the full
//! width or height 180°, each clamped to ±90° as it moves (a `SetField` on the basis; R-451 B3); in slice mode its
//! travel along the drawn normal's direction on the screen, `ŝ`, moves the plane along that normal, so the drawn plane
//! follows the pointer, the cube's full width `2√3·S` the whole range, the travel across `ŝ` doing nothing; where the
//! drawn normal's screen image is shorter than `0.25·S`, the drag reads its vertical travel instead, up moving the plane
//! toward the viewer ([`Reading`]; R-465). A drag is live: its edit is applied every frame the pointer moves it, at most
//! once a frame, so the sliders, the readout and the figure follow it, and the whole drag is one history entry, the app
//! sending each frame's edit under the pointer's hold's key (R-458 F1). The drawing eases toward its targets by the
//! reference's law ([`ease_factor`]; R-451 B4): the contract holds the target from the drag's first frame, so the figure,
//! the sliders, the readout and every `SetField` see it, never an eased value; only the cube's drawing eases (R-465
//! N1). Locked, it carries a gold pin at the anchor, the pivot every basis edit turns about
//! ([`super::manifold_view::about_the_pin`]), and a slice-mode drag is an excursion along the normal through the
//! anchor.
//!
//! Its keys (§G3): the compass is one element in navigation mode, beside its Tilt and Slice buttons; Enter on it
//! starts interaction mode, in which the arrows tilt in tilt mode and move the slice along the normal in slice mode,
//! Shift ×10 and Alt ×0.1 as everywhere (R-409 F3).
//!
//! Its views (R-452; [`views`]): four buttons beside Tilt and Slice, Cube (the default), Plücker, Jacobi and Shape, set
//! what it draws, the mode staying what a drag on the Cube does; in a grid view a drag does nothing, and a click on a
//! cell, or Space on the keyboard's cell cursor, steers the slice: in the Plücker view to that coordinate plane, in the
//! Jacobi and Shape views ([`physical`]; R-550) to its latent preimage, or refuses and logs why. The view
//! is its own GUI state, as its mode is. The keys: the view buttons follow Slice as siblings, Enter on one switching the
//! view; in a grid view's interaction mode the arrows move the cell cursor ([`adjust`]) and Space steers ([`space`]).
//!
//! Its axis buttons (R-459): the Cube view's three edge labels are buttons in both modes, H (chart x), V (chart y) and the
//! third axis, each a dropdown of the dimensions not on the other two ([`choices`]), each pick one history entry
//! ([`pick_edit`]). In Tilt mode the third axis shows what the gesture tilts into ([`third_axis`]), in the gesture's
//! colour, and the cube draws that gesture's plane exactly ([`gesture_view`]); with both angles set into different
//! targets the plane is in no one cube, and the "4D: see Plücker" badge switches to the Plücker view ([`badge_shown`]).

pub mod physical;
pub mod views;

use eframe::egui::{
    self, pos2, vec2, Button, Color32, Painter, Popup, Pos2, Rect, RichText, Sense, Shape, Stroke,
    Ui, UiBuilder, Vec2,
};
use engine::contract::set_field::{Edit, SetField, SimField};
use engine::contract::sim_config::{
    Latent, Lock, Plane, SimConfig, SliceFrame, TiltMap, LATENT_DIM,
};
use engine::contract::view_ui::{Focus, KeyMode};

use crate::dispatch::{self, Class};
use crate::explore::lock::GOLD;
use crate::explore::manifold_view::tilt::{tilt_range, Angles};
use crate::explore::manifold_view::{
    add, axis, chart_coords, close_under_console, frame_edit, norm, normal_edit, plane_edit,
    plane_s, point, saved_tilt, target_choices, target_edit, turned_about, z0_edit, Out, Scratch,
    Target, Touch, View, AXES, Z0_HALF_RANGE,
};
use crate::explore::{
    COMPASS, COMPASS_BADGE, COMPASS_D, COMPASS_D_ENTRIES, COMPASS_H, COMPASS_H_ENTRIES,
    COMPASS_SLICE, COMPASS_TILT, COMPASS_V, COMPASS_VIEW, COMPASS_V_ENTRIES,
};
use crate::keyboard::keymap::Direction;
use crate::keyboard::scopes::{Adjust, Base, Scope, ScopeId, ScopeTree, StepKind};
use crate::keyboard::Keyboard;
use crate::windows::Keys;
use views::CompassView;

/// The compass's title.
pub const TITLE: &str = "Compass";
/// The Tilt button's label (a look choice, R-390).
pub const TILT_BUTTON: &str = "Tilt";
/// The Slice button's label (a look choice, R-390).
pub const SLICE_BUTTON: &str = "Slice";
/// The cube's hover tip in tilt mode, for the reference's drags.
pub const HINT_TILT: &str = "Drag across: tilt q₁ · up and down: tilt q₂";
/// The cube's hover tip in slice mode: the drag along the normal.
pub const HINT_SLICE: &str = "Drag along the normal: move the plane";
/// The pin's label, as 08_lock.png's.
pub const PINNED: &str = "pinned";
/// The badge's text (R-459).
pub const BADGE: &str = "4D: see Plücker";

// --- the reference's numbers (R-451 B6), transcribed from principia_nav_cube.html ------------------------------------

/// The fit's margin: `S = min(0.78·w/(2√3), 0.78·h/4)`.
pub const FIT: f64 = 0.78;
/// The isometric projection's `√3/2`.
pub const ISO: f64 = 0.866_025_403_784_438_6;
/// The light, `(0.35, 1.0, 0.55)`, normalised where it is used.
pub const LIGHT: [f64; 3] = [0.35, 1.0, 0.55];
/// The view, `(1, 1, 1)`, normalised where it is used: the face the viewer sees is lit.
pub const VIEW_DIR: [f64; 3] = [1.0, 1.0, 1.0];
/// The ambient term of the shade `0.2 + 0.8·max(0, n·L)`.
pub const AMBIENT: f64 = 0.2;
/// The depth term's span: the shade gains `(near − 0.5)·0.10`, `±0.05`.
pub const DEPTH_SHADE: f64 = 0.10;
/// The fill's opacity.
pub const FILL_OPACITY: f32 = 0.6;
/// An edge's opacity, `0.28 + 0.55·near`.
pub const EDGE_OPACITY: (f64, f64) = (0.28, 0.55);
/// An edge's width in points, `0.8 + 1.0·near`.
pub const EDGE_WIDTH: (f64, f64) = (0.8, 1.0);
/// The in-plane grid's spacing, in the cube's units.
pub const GRID_STEP: f64 = 0.5;
/// How far the grid reaches either side of the plane's foot, in the cube's units.
pub const GRID_REACH: f64 = 1.9;
/// The grid's opacity.
pub const GRID_OPACITY: f32 = 0.26;
/// The grid's width, in points.
pub const GRID_WIDTH: f32 = 0.7;
/// The outline's width, in points.
pub const OUTLINE_WIDTH: f32 = 1.7;
/// The outline's opacity.
pub const OUTLINE_OPACITY: f32 = 0.9;
/// How far an axis name sits out from its edge, in points.
pub const LABEL_OUT: f64 = 20.0;
/// How far a corner number sits out from its corner, away from the cube's centre, in points.
pub const NUMBER_OUT: f64 = 12.0;
/// An axis name's size, in points.
pub const LABEL_SIZE: f32 = 11.0;
/// A corner number's size, in points.
pub const NUMBER_SIZE: f32 = 9.0;
/// The degrees a drag across the cube's full width, or its full height, tilts.
pub const DRAG_DEGREES: f64 = 180.0;
/// The shortest the drawn unit normal's screen image is, in units of the cube's scale `S`, for a slice-mode drag to read
/// its travel along it; shorter, near the view axis, the drag reads its vertical travel (R-465 N3; a look choice under
/// R-390, the cut of the old compass's `MIN_NORMAL_ON_SCREEN`).
pub const MIN_NORMAL_ON_SCREEN: f64 = 0.25;
/// The easing's base: each frame `v ← v + (target − v)·(1 − 0.0016^dt)`.
pub const EASE_BASE: f64 = 0.0016;
/// The longest frame the easing takes, in seconds.
pub const EASE_DT_CAP: f64 = 0.05;

// --- the compass's own choices ---------------------------------------------------------------------------------------

/// The compass's drawing cut on `s` (R-451 B11): below it no slice is drawn. Numerical, set by the 1e-12 normal check
/// (the normal's error is about `ε/s`); not the guards' 10⁻⁶ ([`super::manifold_view::PLANE_S_CUT`]).
pub const DRAW_CUT: f64 = 1e-3;
/// A cube corner within this of the plane is on it (applied per R-369).
pub const ON_PLANE: f64 = 1e-12;
/// Two points of the cross-section this close are one (applied per R-369).
pub const SAME_POINT: f64 = 1e-9;
/// An eased value this close to its target is at it, so a still compass draws its target exactly (applied per
/// R-369).
pub const EASE_SNAP: f64 = 1e-12;

/// An angle at most this far from 0, in radians, is not set: 0 reached by steps leaves rounding, which the readout already
/// shows as 0.0 (applied per R-369).
pub const ANGLE_SET: f64 = 1e-9;
/// `τ₁`'s gesture colour, an amber (a look choice, R-390; R-459 G7).
pub const GESTURE_TAU1: Color32 = Color32::from_rgb(240, 170, 90);
/// `τ₂`'s gesture colour, a violet (a look choice, R-390; R-459 G7).
pub const GESTURE_TAU2: Color32 = Color32::from_rgb(190, 145, 245);
/// The room around an axis button's text, a side, in points (a look choice, R-390).
pub const AXIS_BUTTON_PAD: f32 = 3.0;
/// The badge's size, in points, in the cube's top-right corner, clear of the drawing (a look choice, R-390; R-459 G8).
pub const BADGE_SIZE: Vec2 = vec2(92.0, 17.0);

/// A point of the cube's frame, `(x, y, z) = (e_a, e_b, e_d)`, `y` the vertical.
pub type P3 = [f64; 3];

/// The cube's eight corners, in the reference's order: `x` outermost, then `y`, then `z`.
pub const CORNERS: [P3; 8] = [
    [-1.0, -1.0, -1.0],
    [-1.0, -1.0, 1.0],
    [-1.0, 1.0, -1.0],
    [-1.0, 1.0, 1.0],
    [1.0, -1.0, -1.0],
    [1.0, -1.0, 1.0],
    [1.0, 1.0, -1.0],
    [1.0, 1.0, 1.0],
];

/// The cube's twelve edges, by their corners in [`CORNERS`], in the reference's order: each pair `i < j` one apart.
pub const EDGES: [(usize, usize); 12] = [
    (0, 1),
    (0, 2),
    (0, 4),
    (1, 3),
    (1, 5),
    (2, 3),
    (2, 6),
    (3, 7),
    (4, 5),
    (4, 6),
    (5, 7),
    (6, 7),
];

/// Width, chart x, the bottom-left edge.
pub const WIDTH_EDGE: [P3; 2] = [[-1.0, -1.0, 1.0], [1.0, -1.0, 1.0]];
/// Depth, the slice axis, the bottom-right edge.
pub const DEPTH_EDGE: [P3; 2] = [[1.0, -1.0, -1.0], [1.0, -1.0, 1.0]];
/// Height, chart y, the left vertical edge.
pub const HEIGHT_EDGE: [P3; 2] = [[-1.0, -1.0, 1.0], [-1.0, 1.0, 1.0]];

fn dot3(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: P3, b: P3) -> P3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn unit(a: P3) -> P3 {
    let len = dot3(a, a).sqrt();
    a.map(|x| x / len)
}

fn sub(a: P3, b: P3) -> P3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// The reference's depth key of a point: `x + z`, larger nearer the viewer.
pub fn key([x, _, z]: P3) -> f64 {
    x + z
}

/// How near a depth key is, in `[0, 1]`: `(key + 2)/4`.
pub fn near(key: f64) -> f64 {
    (key + 2.0) / 4.0
}

/// The reference's isometric projection, fitted to a square: `P(x,y,z) = (CX + S·√3/2·(x − z), CY + S·(½(x + z) −
/// y))`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Iso {
    /// The centre's x, `CX`, in points.
    pub cx: f64,
    /// The centre's y, `CY`, in points.
    pub cy: f64,
    /// The scale `S`, in points per unit.
    pub s: f64,
}

impl Iso {
    /// The projection fitted to `square`, centred: `S = min(0.78·w/(2√3), 0.78·h/4)`.
    pub fn fit(square: Rect) -> Self {
        let (w, h) = (f64::from(square.width()), f64::from(square.height()));
        let centre = square.center();
        Self {
            cx: f64::from(centre.x),
            cy: f64::from(centre.y),
            s: (FIT * w / (4.0 * ISO)).min(FIT * h / 4.0),
        }
    }

    /// Where `p` falls, in points.
    pub fn at(&self, p: P3) -> Pos2 {
        let [x, y] = self.at64(p);
        pos2(x as f32, y as f32)
    }

    /// Where `p` falls, in points, at full precision.
    pub fn at64(&self, [x, y, z]: P3) -> [f64; 2] {
        [
            self.cx + self.s * ISO * (x - z),
            self.cy + self.s * (0.5 * (x + z) - y),
        ]
    }
}

// --- the plane in the cube's frame -----------------------------------------------------------------------------------

/// `v`'s components on the frame `(e_a, e_b, e_d)` of `view`.
pub fn in_frame(v: &Latent, view: &View) -> P3 {
    [v[view.a], v[view.b], v[view.d]]
}

/// The latent vector with components `r` on the frame of `view`.
pub fn lift(r: P3, view: &View) -> Latent {
    add(
        &add(&axis(view.a, r[0]), r[1], &axis(view.b, 1.0)),
        r[2],
        &axis(view.d, 1.0),
    )
}

/// `View::basis`'s `(q₁, q₂)` of `view`, in its cube's frame.
pub fn frame_basis(view: &View) -> (P3, P3) {
    let (q1, q2) = view.basis();
    (in_frame(&q1, view), in_frame(&q2, view))
}

/// R-451 B11's `s = 2|q₁ × q₂| / (|q₁|² + |q₂|²)` of `q₁`, `q₂` in the cube's frame: [`plane_s`] on the three
/// components.
pub fn cube_s(q1: P3, q2: P3) -> f64 {
    let pad = |r: P3| -> Latent { std::array::from_fn(|i| if i < 3 { r[i] } else { 0.0 }) };
    plane_s(&pad(q1), &pad(q2))
}

/// The unit normal `q₁ × q₂ / |q₁ × q₂|` of `view`'s plane in its cube's frame, `View::basis`'s; `None` where
/// `s < `[`DRAW_CUT`], where the compass draws no plane (R-451 B11). Untilted it is the depth axis.
pub fn drawn_normal(view: &View) -> Option<P3> {
    let (q1, q2) = frame_basis(view);
    (cube_s(q1, q2) >= DRAW_CUT).then(|| unit(cross(q1, q2)))
}

/// The point of `z₀`'s components on `e_a`, `e_b` and `e_d` of `view`, each over the half-range, unclamped.
pub fn point_of(z0: &Latent, view: &View) -> P3 {
    in_frame(z0, view).map(|x| x / Z0_HALF_RANGE)
}

/// A plane of the cube's frame: `normal · x = offset`, the normal a unit vector.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cut {
    /// The unit normal.
    pub normal: P3,
    /// The offset.
    pub offset: f64,
}

/// The plane the compass draws for `z₀` and `view`: [`drawn_normal`] through [`point_of`] `z₀`, its offset `n·p`
/// clamped to `±|n|₁`, where the plane still meets the cube (R-451 B2); `None` where `s < `[`DRAW_CUT`].
pub fn cut(z0: &Latent, view: &View) -> Option<Cut> {
    let normal = drawn_normal(view)?;
    let reach: f64 = normal.iter().map(|x| x.abs()).sum();
    let offset = dot3(normal, point_of(z0, view)).clamp(-reach, reach);
    Some(Cut { normal, offset })
}

/// The reference's in-plane basis `(u, v)` of the plane with unit normal `n`: `u = (h × n)/|h × n|`, `h` the vertical
/// unless `n` is near it, then `x`; `v = n × u`.
pub fn plane_basis(n: P3) -> (P3, P3) {
    let helper = if n[1].abs() < 0.9 {
        [0.0, 1.0, 0.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let u = unit(cross(helper, n));
    (u, cross(n, u))
}

/// The cross-section of the plane `cut` with the cube `[−1, 1]³`, ordered round its centroid by the reference's
/// angle in [`plane_basis`]: 3 to 6 points for a plane through the cube's interior, a polygon; at `|offset| = |n|₁`
/// the contact, a face (4 points), an edge (2) or a corner (1); none for a plane past the cube. The points are the
/// corners on the plane (within [`ON_PLANE`]) and the crossings of the edges whose ends lie strictly either side.
pub fn cross_section(cut: Cut) -> Vec<P3> {
    let Cut { normal: n, offset } = cut;
    let side = |p: P3| dot3(n, p) - offset;
    let mut points: Vec<P3> = Vec::new();
    let mut push = |p: P3| {
        if !points
            .iter()
            .any(|q| (0..3).all(|i| (q[i] - p[i]).abs() <= SAME_POINT))
        {
            points.push(p);
        }
    };
    for corner in CORNERS {
        if side(corner).abs() <= ON_PLANE {
            push(corner);
        }
    }
    for (i, j) in EDGES {
        let (a, b) = (CORNERS[i], CORNERS[j]);
        let (da, db) = (side(a), side(b));
        if da.abs() <= ON_PLANE || db.abs() <= ON_PLANE || (da > 0.0) == (db > 0.0) {
            continue;
        }
        let t = da / (da - db);
        push(std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t));
    }
    if points.len() < 3 {
        return points;
    }
    let (u, v) = plane_basis(n);
    let count = points.len() as f64;
    let c: P3 = std::array::from_fn(|k| points.iter().map(|p| p[k]).sum::<f64>() / count);
    let angle = |p: &P3| {
        let d = sub(*p, c);
        dot3(d, v).atan2(dot3(d, u))
    };
    points.sort_by(|a, b| angle(a).total_cmp(&angle(b)));
    points
}

/// The part of the segment `a`–`b` inside the convex polygon `poly`, either winding (Cyrus–Beck); `None` when it misses
/// it or the polygon has no area.
pub fn clip(poly: &[[f64; 2]], a: [f64; 2], b: [f64; 2]) -> Option<([f64; 2], [f64; 2])> {
    let n = poly.len();
    let cross2 = |p: [f64; 2], q: [f64; 2]| p[0] * q[1] - p[1] * q[0];
    let minus = |p: [f64; 2], q: [f64; 2]| [p[0] - q[0], p[1] - q[1]];
    let area: f64 = (0..n).map(|i| cross2(poly[i], poly[(i + 1) % n])).sum();
    if area == 0.0 {
        return None;
    }
    let sign = area.signum();
    let d = minus(b, a);
    let (mut t0, mut t1) = (0.0_f64, 1.0_f64);
    for i in 0..n {
        let (p, q) = (poly[i], poly[(i + 1) % n]);
        let e = minus(q, p);
        // Inside where `num + t·den ≥ 0`.
        let num = sign * cross2(e, minus(a, p));
        let den = sign * cross2(e, d);
        if den == 0.0 {
            if num < 0.0 {
                return None;
            }
            continue;
        }
        let t = -num / den;
        if den > 0.0 {
            t0 = t0.max(t);
        } else {
            t1 = t1.min(t);
        }
    }
    (t0 < t1).then(|| {
        let at = |t: f64| [a[0] + t * d[0], a[1] + t * d[1]];
        (at(t0), at(t1))
    })
}

/// The reference's two-sided Lambert shade of a plane with normal `n`: `0.2 + 0.8·max(0, n·L)`, `n` flipped to face the
/// view.
pub fn face_shade(n: P3) -> f64 {
    let mut n = unit(n);
    if dot3(n, unit(VIEW_DIR)) < 0.0 {
        n = n.map(|x| -x);
    }
    AMBIENT + (1.0 - AMBIENT) * dot3(n, unit(LIGHT)).max(0.0)
}

/// The fill's shade of a slice with normal `n` at depth key `key`: [`face_shade`] plus the depth term, in `[0, 1]`.
pub fn fill_shade(n: P3, key: f64) -> f64 {
    (face_shade(n) + (near(key) - 0.5) * DEPTH_SHADE).clamp(0.0, 1.0)
}

/// The in-plane grid of the slice `cut` with cross-section `poly` (at least 3 points): lines [`GRID_STEP`] apart along
/// [`plane_basis`]'s `u` and `v`, reaching [`GRID_REACH`] either side of the plane's foot `n·offset`, each clipped to
/// the polygon.
pub fn grid(cut: Cut, poly: &[P3]) -> Vec<[P3; 2]> {
    let (u, v) = plane_basis(cut.normal);
    let foot = cut.normal.map(|x| x * cut.offset);
    let flat: Vec<[f64; 2]> = poly
        .iter()
        .map(|p| {
            let d = sub(*p, foot);
            [dot3(d, u), dot3(d, v)]
        })
        .collect();
    let up = |[a, b]: [f64; 2]| -> P3 { std::array::from_fn(|k| foot[k] + a * u[k] + b * v[k]) };
    let steps = (2.0 * GRID_REACH / GRID_STEP + 1e-9).floor() as usize;
    let mut lines = Vec::new();
    for along_u in [true, false] {
        for k in 0..=steps {
            let c = -GRID_REACH + k as f64 * GRID_STEP;
            let (a, b) = if along_u {
                ([c, -GRID_REACH], [c, GRID_REACH])
            } else {
                ([-GRID_REACH, c], [GRID_REACH, c])
            };
            if let Some((p, q)) = clip(&flat, a, b) {
                lines.push([up(p), up(q)]);
            }
        }
    }
    lines
}

// --- the drawing ------------------------------------------------------------------------------------------------------

/// One thing the cube draws, in its depth order.
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    /// An edge, its corners, its opacity and its width in points.
    Edge {
        /// Its first corner.
        from: P3,
        /// Its second corner.
        to: P3,
        /// `0.28 + 0.55·near`.
        opacity: f64,
        /// `0.8 + 1.0·near`, in points.
        width: f64,
    },
    /// The slice, [`Drawing::slice`].
    Slice,
}

/// The slice as drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct SliceDrawing {
    /// Its plane.
    pub cut: Cut,
    /// Its cross-section, ordered: 3 to 6 points a polygon, filled; 2 an edge and 1 a corner, outlined only.
    pub points: Vec<P3>,
    /// Its depth key, the points' mean `x + z`.
    pub key: f64,
    /// The fill's shade, [`fill_shade`].
    pub shade: f64,
    /// The in-plane grid, clipped to the polygon.
    pub grid: Vec<[P3; 2]>,
}

/// A label: its text, its centre in points, and whether it is in the accent colour.
#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    /// The text.
    pub text: String,
    /// Its centre, in points.
    pub at: Pos2,
    /// Whether it takes the accent colour, as the reference's Depth and tilt labels do.
    pub accent: bool,
}

/// What the cube draws, as data: the paint follows it, and the capture records it.
#[derive(Clone, Debug, PartialEq)]
pub struct Drawing {
    /// The projection.
    pub iso: Iso,
    /// The edges and the slice, in drawing order.
    pub items: Vec<Item>,
    /// The slice; `None` where `s < `[`DRAW_CUT`].
    pub slice: Option<SliceDrawing>,
    /// The axis names.
    pub labels: Vec<Label>,
    /// The corner numbers.
    pub numbers: Vec<Label>,
    /// The readout's lines.
    pub readout: Vec<String>,
    /// The lines under the readout: [`axes_lines`].
    pub axes: Vec<String>,
    /// The pin, in the cube's frame, while locked.
    pub pin: Option<P3>,
    /// What the third axis shows.
    pub third: Shows,
    /// Whether the "4D: see Plücker" badge is shown.
    pub badge: bool,
}

/// The cube's edges and `slice` in the reference's drawing order: by depth key, the slice pushed last so it draws
/// after the edges of its own key (a stable sort).
pub fn items(slice: Option<&SliceDrawing>) -> Vec<Item> {
    let mut keyed: Vec<(f64, Item)> = EDGES
        .iter()
        .map(|&(i, j)| {
            let (from, to) = (CORNERS[i], CORNERS[j]);
            let k = (key(from) + key(to)) / 2.0;
            let n = near(k);
            (
                k,
                Item::Edge {
                    from,
                    to,
                    opacity: EDGE_OPACITY.0 + EDGE_OPACITY.1 * n,
                    width: EDGE_WIDTH.0 + EDGE_WIDTH.1 * n,
                },
            )
        })
        .collect();
    if let Some(slice) = slice {
        keyed.push((slice.key, Item::Slice));
    }
    keyed.sort_by(|a, b| a.0.total_cmp(&b.0));
    keyed.into_iter().map(|(_, item)| item).collect()
}

/// The slice the compass draws for `z₀` and `view`: [`cut`]'s cross-section, its depth, shade and grid; `None` where
/// `s < `[`DRAW_CUT`] or the plane misses the cube.
pub fn slice_drawing(z0: &Latent, view: &View) -> Option<SliceDrawing> {
    let cut = cut(z0, view)?;
    let points = cross_section(cut);
    if points.is_empty() {
        return None;
    }
    let key = points.iter().map(|p| key(*p)).sum::<f64>() / points.len() as f64;
    let grid = if points.len() >= 3 {
        grid(cut, &points)
    } else {
        Vec::new()
    };
    Some(SliceDrawing {
        cut,
        shade: fill_shade(cut.normal, key),
        points,
        key,
        grid,
    })
}

// --- the third axis (R-459) -------------------------------------------------------------------------------------------

/// A gesture, each with its colour (R-459 G7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gesture {
    /// The slice along its normal.
    Slice,
    /// `τ₁`, into `X`.
    Tau1,
    /// `τ₂`, into `Y`.
    Tau2,
}

impl Gesture {
    /// Its colour: the slice keeps the theme's accent, the reference's Depth label's (a look choice, R-390).
    pub fn colour(self, visuals: &egui::Visuals) -> Color32 {
        match self {
            Gesture::Slice => visuals.hyperlink_color,
            Gesture::Tau1 => GESTURE_TAU1,
            Gesture::Tau2 => GESTURE_TAU2,
        }
    }
}

/// What the third axis shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shows {
    /// D, the slice normal.
    Normal,
    /// X, `τ₁`'s target.
    X,
    /// Y, `τ₂`'s target.
    Y,
}

impl Shows {
    /// Its letter on the button, and in the breadcrumb.
    pub fn letter(self) -> &'static str {
        match self {
            Shows::Normal => "D",
            Shows::X => "X",
            Shows::Y => "Y",
        }
    }

    /// Its gesture.
    pub fn gesture(self) -> Gesture {
        match self {
            Shows::Normal => Gesture::Slice,
            Shows::X => Gesture::Tau1,
            Shows::Y => Gesture::Tau2,
        }
    }

    /// The dimension it shows on `view`.
    pub fn dimension(self, view: &View) -> usize {
        match self {
            Shows::Normal => view.d,
            Shows::X => view.x,
            Shows::Y => view.y,
        }
    }
}

/// Whether `angle`, in radians, is set: further from 0 than [`ANGLE_SET`].
pub fn is_set(angle: f64) -> bool {
    angle.abs() > ANGLE_SET
}

/// What the third axis shows on `view` in `mode`, `active` the tilt being dragged (R-459): in Slice mode D; in Tilt mode X
/// while `τ₁` is dragged and Y while `τ₂` is, and with nothing dragged X if `τ₁ ≠ 0`, else Y if `τ₂ ≠ 0`, else D.
pub fn third_axis(view: &View, mode: Touch, active: Option<Gesture>) -> Shows {
    if mode == Touch::Slice {
        return Shows::Normal;
    }
    match active {
        Some(Gesture::Tau1) => Shows::X,
        Some(Gesture::Tau2) => Shows::Y,
        _ if is_set(view.tau1) => Shows::X,
        _ if is_set(view.tau2) => Shows::Y,
        _ => Shows::Normal,
    }
}

/// Whether the cube shows the badge: both angles set, into different targets (R-459 G8).
pub fn badge_shown(view: &View) -> bool {
    is_set(view.tau1) && is_set(view.tau2) && view.x != view.y
}

/// Which plane the cube draws on `view` (R-459 G6): in Tilt mode the third axis's; in Slice mode R-451 B2's in
/// `(e_a, e_b, e_D)`, but with the badge shown the plane the third axis's rule picks at rest.
pub fn drawn_gesture(view: &View, mode: Touch, active: Option<Gesture>) -> Shows {
    if mode == Touch::Slice && !badge_shown(view) {
        return Shows::Normal;
    }
    third_axis(
        view,
        Touch::Tilt,
        if mode == Touch::Slice { None } else { active },
    )
}

/// `view` as `shows` draws it (R-459 G6): `View::basis` with the other angle at 0, unless the targets are one, in the
/// frame `(e_a, e_b, e_T)`, `T` the dimension shown. [`Shows::Normal`] is `view` as it is.
pub fn view_of_gesture(view: &View, shows: Shows) -> View {
    match shows {
        Shows::Normal => *view,
        Shows::X => View {
            d: view.x,
            tau2: if view.x == view.y { view.tau2 } else { 0.0 },
            ..*view
        },
        Shows::Y => View {
            d: view.y,
            tau1: if view.x == view.y { view.tau1 } else { 0.0 },
            ..*view
        },
    }
}

/// The view the cube draws for `view`, in `mode`, `active` the tilt being dragged ([`drawn_gesture`], [`view_of_gesture`]).
pub fn gesture_view(view: &View, mode: Touch, active: Option<Gesture>) -> View {
    view_of_gesture(view, drawn_gesture(view, mode, active))
}

// --- the axis buttons (R-459) -----------------------------------------------------------------------------------------

/// One of the cube's three axis buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    /// H, chart x, the bottom-left edge.
    H,
    /// V, chart y, the left vertical edge.
    V,
    /// The third axis, the bottom-right edge.
    D,
}

/// The three buttons, in their siblings' order (R-459 G9), each with its scope and its dropdown's entries.
pub const AXIS_BUTTONS: [(Edge, ScopeId, [ScopeId; LATENT_DIM]); 3] = [
    (Edge::H, COMPASS_H, COMPASS_H_ENTRIES),
    (Edge::V, COMPASS_V, COMPASS_V_ENTRIES),
    (Edge::D, COMPASS_D, COMPASS_D_ENTRIES),
];

/// The dimensions `edge`'s dropdown lists on `view`, in [`AXES`]'s order (R-459 G2): H those not V's or the normal, V
/// those not H's or the normal, the third axis those not in the plane, the same six whichever it shows.
pub fn choices(view: &View, edge: Edge) -> Vec<usize> {
    match edge {
        Edge::H => (0..LATENT_DIM)
            .filter(|&i| i != view.b && i != view.d)
            .collect(),
        Edge::V => (0..LATENT_DIM)
            .filter(|&i| i != view.a && i != view.d)
            .collect(),
        Edge::D => target_choices(view.a, view.b),
    }
}

/// The pick of `to` on `edge` for `sim`'s chart, `shows` what the third axis shows (R-459 G3): H or V the new axis pair at
/// the kept scale, the tilts and `γ` 0, the slice frame following in the same edit ([`plane_edit`]); the third axis the
/// slice normal ([`normal_edit`]) or the target it shows ([`target_edit`]). `None` for the dimension it already is, or
/// one its dropdown does not offer.
pub fn pick_edit(sim: &SimConfig, edge: Edge, to: usize, shows: Shows) -> Option<SetField> {
    let view = View::read(sim);
    if !choices(&view, edge).contains(&to) {
        return None;
    }
    let (a, b) = match edge {
        Edge::H => (to, view.b),
        Edge::V => (view.a, to),
        Edge::D => {
            return match shows {
                Shows::Normal => normal_edit(&view, to),
                Shows::X => target_edit(&view, Target::X, to),
                Shows::Y => target_edit(&view, Target::Y, to),
            }
        }
    };
    ((a, b) != (view.a, view.b))
        .then(|| plane_edit(sim, (axis(a, view.scale), axis(b, view.scale))))
}

/// Enter on an axis button's dropdown's entry `id`, as a click on it: the pick, one edit. Whether `id` is such an entry.
pub fn pick(id: &str, sim: &SimConfig, scratch: &mut Scratch, out: &mut Out) -> bool {
    let found = AXIS_BUTTONS
        .iter()
        .find_map(|(edge, _, entries)| entries.iter().position(|e| *e == id).map(|to| (*edge, to)));
    let Some((edge, to)) = found else {
        return false;
    };
    let shows = third_axis(
        &View::read(sim),
        scratch.compass.mode,
        scratch.compass.active(),
    );
    if let Some(edit) = pick_on(sim, scratch, edge, to, shows) {
        out.edit(edit, None, scratch);
    }
    true
}

/// [`pick_edit`] on the active chart: on a chart saved at a tilt the third axis's target is one of the targets that chart
/// offers, tilted in its frame, and its slice normal moves the frame's alone.
fn pick_on(
    sim: &SimConfig,
    scratch: &Scratch,
    edge: Edge,
    to: usize,
    shows: Shows,
) -> Option<SetField> {
    let Some(chart) = scratch.charts.tilting(sim).filter(|_| edge == Edge::D) else {
        return pick_edit(sim, edge, to, shows);
    };
    match shows {
        Shows::X => saved_tilt::pick(chart, sim, Target::X, to),
        Shows::Y => saved_tilt::pick(chart, sim, Target::Y, to),
        Shows::Normal => {
            let frame = sim.slice.frame;
            let index = u32::try_from(to).ok()?;
            let offered = choices(&View::read(sim), edge).contains(&to);
            (offered && index != frame.normal).then(|| {
                let moved = SliceFrame {
                    normal: index,
                    ..frame
                };
                frame_edit(moved, None)
            })
        }
    }
}

/// The tilt edit turning `τ₁` by `d1` and `τ₂` by `d2` degrees on the active chart: [`tilt`], or on a chart saved at a
/// tilt its own in the frame of its pair.
fn turned(sim: &SimConfig, scratch: &Scratch, d1: f64, d2: f64) -> Option<SetField> {
    match scratch.charts.tilting(sim) {
        Some(chart) => {
            let now = saved_tilt::angles(sim);
            saved_tilt::turn(chart, sim, now.tau1 + d1, now.tau2 + d2)
        }
        None => Some(tilt(&sim.plane, &sim.slice.frame, d1, d2)),
    }
}

/// An axis name on the edge `edge`, centred on it and pushed [`LABEL_OUT`] outward from the cube's centre.
pub fn edge_label(iso: &Iso, edge: [P3; 2], text: String, accent: bool) -> Label {
    let ([ax, ay], [bx, by]) = (iso.at64(edge[0]), iso.at64(edge[1]));
    let (dx, dy) = (bx - ax, by - ay);
    let len = dx.hypot(dy);
    let (mx, my) = ((ax + bx) / 2.0, (ay + by) / 2.0);
    let (mut px, mut py) = (-dy / len, dx / len);
    if (mx - iso.cx) * px + (my - iso.cy) * py < 0.0 {
        (px, py) = (-px, -py);
    }
    Label {
        text,
        at: pos2((mx + px * LABEL_OUT) as f32, (my + py * LABEL_OUT) as f32),
        accent,
    }
}

/// The labels of `mode` in `view`'s frame with nothing dragged ([`labels_showing`]).
pub fn labels(iso: &Iso, view: &View, mode: Touch) -> Vec<Label> {
    labels_showing(iso, view, third_axis(view, mode, None))
}

/// The three edges' labels in both modes, Width "H z_α", Depth what the third axis shows, "D z_q3" or "X z_q3", the accent
/// its alone, and Height "V z_β" (R-459 G1).
pub fn labels_showing(iso: &Iso, view: &View, shows: Shows) -> Vec<Label> {
    vec![
        edge_label(iso, WIDTH_EDGE, format!("H {}", AXES[view.a]), false),
        edge_label(
            iso,
            DEPTH_EDGE,
            format!("{} {}", shows.letter(), AXES[shows.dimension(view)]),
            true,
        ),
        edge_label(iso, HEIGHT_EDGE, format!("V {}", AXES[view.b]), false),
    ]
}

/// Slice mode's corner numbers: −1.0 and 1.0 at the ends of Width, Depth and Height, one number per corner, each
/// [`NUMBER_OUT`] out from the cube's centre; tilt mode has none.
pub fn numbers(iso: &Iso, mode: Touch) -> Vec<Label> {
    if mode == Touch::Tilt {
        return Vec::new();
    }
    let mut seen: Vec<((i64, i64), [f64; 2], &str)> = Vec::new();
    for edge in [WIDTH_EDGE, DEPTH_EDGE, HEIGHT_EDGE] {
        for (corner, text) in [(edge[0], "−1.0"), (edge[1], "1.0")] {
            let s = iso.at64(corner);
            let place = (s[0].round() as i64, s[1].round() as i64);
            if !seen.iter().any(|(p, _, _)| *p == place) {
                seen.push((place, s, text));
            }
        }
    }
    seen.into_iter()
        .map(|(_, [x, y], text)| {
            let (ox, oy) = (x - iso.cx, y - iso.cy);
            let len = ox.hypot(oy);
            Label {
                text: text.to_owned(),
                at: pos2(
                    (x + ox / len * NUMBER_OUT) as f32,
                    (y + oy / len * NUMBER_OUT) as f32,
                ),
                accent: false,
            }
        })
        .collect()
}

/// A signed value as the reference writes it: "+" before a value ≥ 0, `decimals` places.
pub fn signed(value: f64, decimals: usize) -> String {
    let value = value + 0.0;
    let sign = if value >= 0.0 { "+" } else { "" };
    format!("{sign}{value:.decimals$}")
}

/// An angle in degrees as the readout names it with its target, one decimal: signed as [`signed`], but "0.0" bare, as
/// R-457 E6's "τ₂ → z_μ1 0.0°" reads.
pub fn angle_text(degrees: f64) -> String {
    let text = signed(degrees, 1);
    match text.as_str() {
        "+0.0" | "-0.0" => "0.0".to_owned(),
        _ => text,
    }
}

/// The tilt as the readout reads it, both targets named with their angles: "τ₁ → z_q3 +12.0° · τ₂ → z_μ1 0.0°"
/// (R-457 E6), whatever the compass's mode.
pub fn tilt_readout(view: &View) -> String {
    let a = Angles::of(view);
    format!(
        "τ₁ → {} {}° · τ₂ → {} {}°",
        AXES[view.x],
        angle_text(a.tau1),
        AXES[view.y],
        angle_text(a.tau2)
    )
}

/// The rotation as the readout reads it: "γ +0.0°" (§G2: the compass reads out the tilt and rotation angles).
pub fn rotation_readout(view: &View) -> String {
    format!("γ {}°", signed(Angles::of(view).gamma, 1))
}

/// The readout of `mode` for `z₀` and `view`, values only, the mode being the lit Tilt or Slice button:
/// slice mode, "plane ⟂ `<axis>`" untilted, then the targets, or the tilt alone with a tilt set, then
/// "`<axis>` = +0.25 of range", `<axis>` the slice normal; tilt mode, the tilt and the rotation. Both targets are named
/// with their angles in either mode. Where `s < `[`DRAW_CUT`], a line "no plane drawn: s < 10⁻³ at τ₁ = <τ₁>°, τ₂ = <τ₂>° (Lean each axis)"
/// (under Lean each axis only: Tip as sheet's basis is orthonormal). The warnings, the mirrored
/// partner and the components are [`axes_lines`], drawn under the readout.
pub fn readout(z0: &Latent, view: &View, mode: Touch) -> Vec<String> {
    readout_active(z0, view, mode, None)
}

/// [`readout`] with `active` the tilt being dragged: the line where no plane is drawn is of the plane the cube draws
/// ([`gesture_view`]).
pub fn readout_active(
    z0: &Latent,
    view: &View,
    mode: Touch,
    active: Option<Gesture>,
) -> Vec<String> {
    let axis = AXES[view.d];
    let tilted = view.tau1 != 0.0 || view.tau2 != 0.0;
    let mut lines = match mode {
        Touch::Slice => {
            let mut lines = if tilted {
                vec![tilt_readout(view)]
            } else {
                vec![format!("plane ⟂ {axis}"), tilt_readout(view)]
            };
            lines.push(format!(
                "{axis} = {} of range",
                signed(z0[view.d] / Z0_HALF_RANGE, 2)
            ));
            lines
        }
        Touch::Tilt => vec![tilt_readout(view), rotation_readout(view)],
    };
    if drawn_normal(&gesture_view(view, mode, active)).is_none() {
        let a = Angles::of(view);
        lines.push(format!(
            "no plane drawn: s < 10⁻³ at τ₁ = {}°, τ₂ = {}° (Lean each axis)",
            signed(a.tau1, 1),
            signed(a.tau2, 1)
        ));
    }
    lines
}

/// The column's lines under the readout: Lean each axis's warnings ([`lean_warnings`]),
/// past 90° of tip the mirrored partner ([`mirrored_line`]), last the components of the stored basis `(q₁, q₂)`
/// ([`components`]). The plan is unclear here: it puts these lines in the readout, but the readout is what the bottom
/// row's least height and the compass's least width hold whole, and five more lines fit neither, nor the artboard's
/// window; chose a block of its own under the readout, in the column's scroll and outside what the focus on the compass
/// element brings into view, because it keeps every least size as measured and the keys' readout in view.
pub fn axes_lines(view: &View, q1: &Latent, q2: &Latent) -> Vec<String> {
    let mut lines = lean_warnings(view);
    lines.extend(mirrored_line(view));
    lines.extend(components(q1, q2));
    lines
}

/// A term of a component line below this is omitted: what two decimals round to 0.00.
pub const COMPONENT_CUT: f64 = 0.005;

/// The unit vector `v/|v|` on the dimensions that carry it as the readout writes it: each term to two
/// decimals, named as the cube's buttons name the dimensions, a term below [`COMPONENT_CUT`] omitted, "0" for none:
/// "0.72 z_α − 0.28 z_β + 0.63 z_q3".
pub fn component_text(v: &Latent) -> String {
    let length = norm(v);
    let mut text = String::new();
    for (i, x) in v.iter().enumerate() {
        let c = if length > 0.0 { x / length } else { 0.0 };
        if c.abs() < COMPONENT_CUT {
            continue;
        }
        let sign = match (text.is_empty(), c < 0.0) {
            (true, false) => "",
            (true, true) => "−",
            (false, false) => " + ",
            (false, true) => " − ",
        };
        text += &format!("{sign}{:.2} {}", c.abs(), AXES[i]);
    }
    if text.is_empty() {
        "0".to_owned()
    } else {
        text
    }
}

/// The readout's components of each screen axis under either map: "H = 0.72 z_α − 0.28 z_β + 0.63 z_q3"
/// and "V = …", the unit vectors of the stored `q₁` and `q₂`, the basis the decoder reads: so a typed basis no angles
/// give under the map shows its own axes, not the reading's.
pub fn components(q1: &Latent, q2: &Latent) -> [String; 2] {
    [
        format!("H = {}", component_text(q1)),
        format!("V = {}", component_text(q2)),
    ]
}

/// The total tip `m = √(τ₁² + τ₂²)` of `(τ₁, τ₂)` in degrees and the angles the rotation is made with, wrapped in total
/// tip past 180°, `τ·(m − 360)/m`: `(m, τ₁, τ₂)` of the wrapped angles.
pub fn wrapped(tau1: f64, tau2: f64) -> (f64, f64, f64) {
    let m = engine::exact::hypot(tau1, tau2);
    if m > 180.0 {
        let k = (m - 360.0) / m;
        let (t1, t2) = (tau1 * k, tau2 * k);
        (engine::exact::hypot(t1, t2), t1, t2)
    } else {
        (m, tau1, tau2)
    }
}

/// The 180° partner of `(τ₁, τ₂)` in degrees: `τ′ = τ·(m − 180)/m` of the wrapped angles, the same plane,
/// its basis mirrored; `None` at no tip.
pub fn partner(tau1: f64, tau2: f64) -> Option<(f64, f64)> {
    let (m, t1, t2) = wrapped(tau1, tau2);
    (m > 0.0).then(|| {
        let k = (m - 180.0) / m;
        (t1 * k, t2 * k)
    })
}

/// "same plane as (τ₁′, τ₂′), mirrored" where the tip is past 90°, `τ′` [`partner`]'s, one decimal,
/// signed: under the rotation Tip as sheet makes, one target or one angle set. The comparison is the readout's alone and
/// never written back. The plan is unclear here: with two targets and both angles set each axis turns on its own, and
/// `τ·(m − 180)/m` is no partner of it; chose no line there, because the formula R4 gives is the rotation's.
pub fn mirrored_line(view: &View) -> Option<String> {
    let a = Angles::of(view);
    let single = a.tau1 == 0.0 || a.tau2 == 0.0;
    let rotation = single || (view.map == TiltMap::Sheet && view.x == view.y);
    if !rotation {
        return None;
    }
    let (m, _, _) = wrapped(a.tau1, a.tau2);
    if m <= 90.0 {
        return None;
    }
    let (p1, p2) = partner(a.tau1, a.tau2)?;
    Some(format!(
        "same plane as ({}°, {}°), mirrored",
        signed(p1, 1),
        signed(p2, 1)
    ))
}

/// Lean each axis's warnings with one target: "dead zone: |τ₁| = 90°, τ₂ does not move the plane" (or
/// with the indices swapped) where one displayed angle (one decimal) reads ±90.0°, and "axes at θ°", `cos θ = sin τ₁
/// sin τ₂`, one decimal, where it does not read 90.0°. None under Tip as sheet, or with two targets, whose bases are
/// orthonormal; the corner, both at ±90°, is the "no plane drawn" line.
pub fn lean_warnings(view: &View) -> Vec<String> {
    if view.map != TiltMap::Lean || view.x != view.y {
        return Vec::new();
    }
    let a = Angles::of(view);
    let right = |t: f64| format!("{:.1}", t.abs()) == "90.0";
    let mut lines = Vec::new();
    match (right(a.tau1), right(a.tau2)) {
        (true, false) => lines.push("dead zone: |τ₁| = 90°, τ₂ does not move the plane".to_owned()),
        (false, true) => lines.push("dead zone: |τ₂| = 90°, τ₁ does not move the plane".to_owned()),
        _ => {}
    }
    let theta = (view.tau1.sin() * view.tau2.sin())
        .clamp(-1.0, 1.0)
        .acos()
        .to_degrees();
    let shown = format!("{theta:.1}");
    if shown != "90.0" {
        lines.push(format!("axes at {shown}°"));
    }
    lines
}

/// `line` of the readout in its parts split at " · ", separators with what comes before, each with whether it is the
/// third axis's, `gesture`'s, that takes its colour (R-459 G7): `τ₁`'s or `τ₂`'s target, or the slice normal's position
/// and "plane ⟂", `normal` its name.
pub fn line_parts(line: &str, gesture: Gesture, normal: &str) -> Vec<(String, bool)> {
    let at = format!("{normal} = ");
    let parts: Vec<&str> = line.split(" · ").collect();
    let last = parts.len() - 1;
    parts
        .iter()
        .enumerate()
        .map(|(i, part)| {
            let active = match gesture {
                Gesture::Tau1 => part.starts_with("τ₁ →"),
                Gesture::Tau2 => part.starts_with("τ₂ →"),
                Gesture::Slice => part.starts_with("plane ⟂") || part.starts_with(&at),
            };
            let sep = if i < last { " · " } else { "" };
            (format!("{part}{sep}"), active)
        })
        .collect()
}

/// Where the pin goes in the cube's frame, while locked: the anchor's chart point `(s, t)` on `plane`, `z(s, t)`'s
/// components over the half-range; where the guards read no plane ([`chart_coords`] is `None`), the anchor's own
/// components. `None` while free.
pub fn pin(plane: &Plane, view: &View, lock: &Lock) -> Option<P3> {
    if !lock.locked {
        return None;
    }
    let at = chart_coords(plane, &lock.z_locked).map_or(lock.z_locked, |(s, t)| point(plane, s, t));
    Some(point_of(&at, view))
}

/// What the cube draws in `square` for the plane `plane`, read in `view`'s frame, in `mode`, with `lock`.
pub fn drawing(square: Rect, plane: &Plane, view: &View, mode: Touch, lock: &Lock) -> Drawing {
    drawing_of(square, plane, view, view, mode, None, lock)
}

/// [`drawing`], the plane drawn from `shown`, what the compass shows, by the rule of `target`, the contract's view, with
/// `active` the tilt being dragged (R-459 G6).
pub fn drawing_of(
    square: Rect,
    plane: &Plane,
    shown: &View,
    target: &View,
    mode: Touch,
    active: Option<Gesture>,
    lock: &Lock,
) -> Drawing {
    let iso = Iso::fit(square);
    let third = third_axis(target, mode, active);
    let drawn = view_of_gesture(shown, drawn_gesture(target, mode, active));
    let slice = slice_drawing(&plane.z0, &drawn);
    Drawing {
        iso,
        items: items(slice.as_ref()),
        slice,
        labels: labels_showing(&iso, target, third),
        numbers: numbers(&iso, mode),
        readout: readout_active(&plane.z0, target, mode, active),
        axes: axes_lines(target, &plane.q1, &plane.q2),
        pin: pin(plane, &drawn, lock),
        third,
        badge: badge_shown(target),
    }
}

// --- the colours (look choices, R-390; R-451 B6) ---------------------------------------------------------------------

/// The edges' colour: the dark theme's stroke colour, its opacity by the reference's law.
pub fn edge_colour(visuals: &egui::Visuals) -> Color32 {
    visuals.widgets.noninteractive.fg_stroke.color
}

/// The fill's two tones, dark to light: the theme's selection fill and its selection stroke.
pub fn fill_tones(visuals: &egui::Visuals) -> (Color32, Color32) {
    (visuals.selection.bg_fill, visuals.selection.stroke.color)
}

/// The fill's colour at `shade`, between [`fill_tones`], opaque; the fill draws it at [`FILL_OPACITY`].
pub fn fill_colour(visuals: &egui::Visuals, shade: f64) -> Color32 {
    let (dark, light) = fill_tones(visuals);
    let mix = |a: u8, b: u8| (f64::from(a) + (f64::from(b) - f64::from(a)) * shade) as u8;
    Color32::from_rgb(
        mix(dark.r(), light.r()),
        mix(dark.g(), light.g()),
        mix(dark.b(), light.b()),
    )
}

/// The grid's and the outline's colour: the theme's selection stroke.
pub fn plane_colour(visuals: &egui::Visuals) -> Color32 {
    visuals.selection.stroke.color
}

/// The colour of a label: the theme's strong text, or its accent, the hyperlink colour.
pub fn label_colour(visuals: &egui::Visuals, accent: bool) -> Color32 {
    if accent {
        visuals.hyperlink_color
    } else {
        visuals.strong_text_color()
    }
}

/// The colour `label` of `drawing` is painted in: the third axis's its gesture's, the others the theme's text colour
/// (R-459 G7).
pub fn drawn_label_colour(visuals: &egui::Visuals, drawing: &Drawing, label: &Label) -> Color32 {
    if label.accent {
        drawing.third.gesture().colour(visuals)
    } else {
        label_colour(visuals, false)
    }
}

/// Paints `drawing` with `painter`.
pub fn paint(painter: &Painter, visuals: &egui::Visuals, drawing: &Drawing) {
    let iso = drawing.iso;
    for item in &drawing.items {
        match item {
            Item::Edge {
                from,
                to,
                opacity,
                width,
            } => {
                painter.line_segment(
                    [iso.at(*from), iso.at(*to)],
                    Stroke::new(
                        *width as f32,
                        edge_colour(visuals).gamma_multiply(*opacity as f32),
                    ),
                );
            }
            Item::Slice => {
                if let Some(slice) = &drawing.slice {
                    paint_slice(painter, visuals, &iso, slice);
                }
            }
        }
    }
    for label in &drawing.labels {
        painter.text(
            label.at,
            egui::Align2::CENTER_CENTER,
            &label.text,
            egui::FontId::proportional(LABEL_SIZE),
            drawn_label_colour(visuals, drawing, label),
        );
    }
    for number in &drawing.numbers {
        painter.text(
            number.at,
            egui::Align2::CENTER_CENTER,
            &number.text,
            egui::FontId::proportional(NUMBER_SIZE),
            visuals.weak_text_color(),
        );
    }
    if let Some(at) = drawing.pin {
        let centre = iso.at(at);
        let head = centre - vec2(0.0, 18.0);
        painter.line_segment([centre, head], Stroke::new(2.0, GOLD));
        painter.circle_filled(centre, 3.0, GOLD);
        painter.circle_filled(head, 5.0, GOLD);
        painter.text(
            head + vec2(8.0, 0.0),
            egui::Align2::LEFT_CENTER,
            PINNED,
            egui::FontId::monospace(10.0),
            GOLD,
        );
    }
}

/// Paints the slice: a polygon filled, its grid and its outline; an edge or a corner contact outlined only.
fn paint_slice(painter: &Painter, visuals: &egui::Visuals, iso: &Iso, slice: &SliceDrawing) {
    let screen: Vec<Pos2> = slice.points.iter().map(|p| iso.at(*p)).collect();
    let outline = Stroke::new(
        OUTLINE_WIDTH,
        plane_colour(visuals).gamma_multiply(OUTLINE_OPACITY),
    );
    match screen.len() {
        1 => {
            painter.circle_filled(screen[0], OUTLINE_WIDTH, outline.color);
        }
        2 => {
            painter.line_segment([screen[0], screen[1]], outline);
        }
        _ => {
            painter.add(Shape::convex_polygon(
                screen.clone(),
                fill_colour(visuals, slice.shade).gamma_multiply(FILL_OPACITY),
                Stroke::NONE,
            ));
            let grid = Stroke::new(
                GRID_WIDTH,
                plane_colour(visuals).gamma_multiply(GRID_OPACITY),
            );
            for [a, b] in &slice.grid {
                painter.line_segment([iso.at(*a), iso.at(*b)], grid);
            }
            painter.add(Shape::closed_line(screen, outline));
        }
    }
}

// --- the drags, the easing and the edits -----------------------------------------------------------------------------

/// How a slice-mode drag reads the pointer's travel (R-465): along the drawn normal's screen direction `ŝ`, or, where
/// that normal points near the viewer, vertically; a plane the compass does not draw reads nothing (R-451 B11).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reading {
    /// Along `ŝ`, the unit vector of `P(n̂) − P(0)` on the screen, `y` down.
    Along([f64; 2]),
    /// Vertically, up moving the plane along `n̂` times this sign, `+1` where `n̂` faces the viewer (`n̂·(1, 1, 1) > 0`),
    /// else `−1`, so up moves the plane toward the viewer (R-465 N3).
    Vertical(f64),
    /// Nothing: where `s < `[`DRAW_CUT`] the compass draws no normal to move along.
    Nothing,
}

/// The screen image of the unit normal `n` of the cube's frame, `(P(n) − P(0))/S`, `y` down, [`Iso`]'s projection.
pub fn normal_on_screen(n: P3) -> [f64; 2] {
    [ISO * (n[0] - n[2]), 0.5 * (n[0] + n[2]) - n[1]]
}

/// How a slice-mode drag on `view`'s plane reads the pointer (R-465): along `ŝ` where the drawn normal's screen image is
/// at least [`MIN_NORMAL_ON_SCREEN`]`·S` long, else vertically toward the viewer, and nothing where the compass draws no
/// plane.
pub fn reading(view: &View) -> Reading {
    drawn_normal(view).map_or(Reading::Nothing, reading_of)
}

/// How a slice-mode drag reads the pointer on a plane whose drawn normal is `n`: along `ŝ` where `n`'s screen image is
/// at least [`MIN_NORMAL_ON_SCREEN`]`·S` long, else vertically, `+1` where `n·(1, 1, 1) > 0`, else `−1`.
pub fn reading_of(n: P3) -> Reading {
    let [x, y] = normal_on_screen(n);
    let len = engine::exact::hypot(x, y);
    if len < MIN_NORMAL_ON_SCREEN {
        let facing = dot3(n, VIEW_DIR) > 0.0;
        Reading::Vertical(if facing { 1.0 } else { -1.0 })
    } else {
        Reading::Along([x / len, y / len])
    }
}

/// The cube's full screen width at scale `s`, `2√3·S`, the projection of `[−1, 1]³`'s width: a slice-mode drag of it
/// moves the slice across the whole range (R-451 B3, R-465 N3).
pub fn cube_width(s: f64) -> f64 {
    4.0 * ISO * s
}

/// A drag on the compass in progress: its targets, moved as the pointer moves, as the reference's are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drag {
    /// What it does: the mode when it started, tilting or slicing.
    pub mode: Touch,
    /// `(τ₁, τ₂)` in degrees when it started.
    pub from: (f64, f64),
    /// The tilt's targets `(τ₁, τ₂)` in degrees, each clamped to [`Drag::range`] as the pointer moves.
    pub tau: (f64, f64),
    /// The tilts' span under the map when it started: ±180° under Tip as sheet, ±90° under Lean each axis.
    pub range: (f64, f64),
    /// The slice's move along the drawn plane's normal since it started, in `z₀`'s units.
    pub amount: f64,
    /// The plane `(z₀, q₁, q₂)` when it started, which [`drag_edit`] reads. The app's frames do not: each folds the
    /// frame's move onto the state as it stands ([`take`]), so an edit made during the drag is kept.
    pub start: (Latent, Latent, Latent),
    /// How a slice-mode drag reads the pointer, from the plane when it started (R-465).
    pub reading: Reading,
    /// The anchor `z_locked` when it started, locked; none free.
    pub anchor: Option<Latent>,
    /// The plane's point at the anchor's chart point when it started, `z₀ + (2s−1)q₁ + (2t−1)q₂`: every frame turns
    /// about its chart point on the frame's plane while the lock is the same (R-458 F1; R-451 B11). The drag's own frames
    /// keep it at `(s, t)`, so they add up to the whole drag's whatever the frames' split; a pan or centre on pin moves
    /// `z₀` in the plane and a zoom keeps the plane, so it follows the pin through either. None free, or where the plane
    /// gave the anchor no chart point (a corner): the drag then passes as free.
    pub pivot: Option<Latent>,
}

impl Drag {
    /// A drag in `mode` starting on `plane`, read with the slice frame `frame`.
    pub fn start(mode: Touch, plane: &Plane, frame: &SliceFrame) -> Self {
        let view = View::framed(plane, Some(frame));
        let a = Angles::read_framed(plane, frame);
        Self {
            mode,
            from: (a.tau1, a.tau2),
            tau: (a.tau1, a.tau2),
            range: tilt_range(view.map),
            amount: 0.0,
            start: (plane.z0, plane.q1, plane.q2),
            reading: reading(&gesture_view(&view, Touch::Slice, None)),
            anchor: None,
            pivot: None,
        }
    }

    /// This drag, starting on `plane` under `lock`: its pin read there, the anchor's chart point.
    pub fn pinned(self, plane: &Plane, lock: &Lock) -> Self {
        let anchor = lock.locked.then_some(lock.z_locked);
        Self {
            anchor,
            pivot: anchor
                .and_then(|z| chart_coords(plane, &z))
                .map(|(s, t)| point(plane, s, t)),
            ..self
        }
    }

    /// The chart point a frame of this drag turns about under `lock`, on `plane`: that of the point [`Drag::pivot`] read
    /// when it began while the lock is the one it began under, else the anchor's (a lock set or moved during the drag).
    pub fn pivot_under(&self, plane: &Plane, lock: &Lock) -> Option<(f64, f64)> {
        let anchor = lock.locked.then_some(lock.z_locked);
        if anchor == self.anchor {
            self.pivot.and_then(|p| chart_coords(plane, &p))
        } else {
            anchor.and_then(|z| chart_coords(plane, &z))
        }
    }

    /// The plane when it started.
    pub fn start_plane(&self) -> Plane {
        let (z0, q1, q2) = self.start;
        Plane { z0, q1, q2 }
    }

    /// The tilt this drag is: in tilt mode the angle it has moved further since it began, `τ₁` on a tie (R-459 G5); none
    /// for a slice.
    pub fn gesture(&self) -> Option<Gesture> {
        (self.mode == Touch::Tilt).then(|| {
            let moved = |tau: f64, from: f64| (tau - from).abs();
            if moved(self.tau.1, self.from.1) > moved(self.tau.0, self.from.0) {
                Gesture::Tau2
            } else {
                Gesture::Tau1
            }
        })
    }

    /// The pointer moved by `delta` over the cube's `square`: in tilt mode `τ₁` by the horizontal travel over the
    /// width and `τ₂` by the vertical over the height, up raising it, [`DRAG_DEGREES`] across, each clamped to the map's
    /// span; in slice mode the travel as [`Reading`] reads it moves the slice, the cube's full width
    /// ([`cube_width`]) the whole range `2·`[`Z0_HALF_RANGE`] (R-465).
    pub fn moved(&mut self, delta: Vec2, square: Rect) {
        let (x, y) = (f64::from(delta.x), f64::from(delta.y));
        match self.mode {
            Touch::Tilt => {
                let dx = x / f64::from(square.width());
                let dy = y / f64::from(square.height());
                let (lo, hi) = self.range;
                self.tau.0 = (self.tau.0 + dx * DRAG_DEGREES).clamp(lo, hi);
                self.tau.1 = (self.tau.1 - dy * DRAG_DEGREES).clamp(lo, hi);
            }
            Touch::Slice => {
                let travel = match self.reading {
                    Reading::Along([sx, sy]) => x * sx + y * sy,
                    Reading::Vertical(sign) => -y * sign,
                    Reading::Nothing => return,
                };
                let width = cube_width(Iso::fit(square).s);
                self.amount += travel / width * 2.0 * Z0_HALF_RANGE;
            }
        }
    }
}

/// The edit setting `drag`'s targets on `plane`, the plane it started on, read with the slice frame `frame`, sent each
/// frame the drag moves them (R-458 F1): the tilt to its targets, `γ` kept, or `z₀` moved along the drawn plane's normal
/// by its amount; none for a slice where the compass draws no plane (R-451 B11).
pub fn drag_edit(plane: &Plane, frame: &SliceFrame, drag: &Drag) -> Option<SetField> {
    match drag.mode {
        Touch::Tilt => {
            let view = View::framed(plane, Some(frame));
            let to = Angles {
                tau1: drag.tau.0,
                tau2: drag.tau.1,
                gamma: Angles::read_framed(plane, frame).gamma,
            };
            Some(dispatch::one(plane, Class::Tilt { from: view, to }))
        }
        Touch::Slice => slice(plane, frame, drag.amount),
    }
}

/// The unit normal of `plane` as the compass draws it in slice mode, in the latent space: [`drawn_normal`] on the preset's
/// `(e_a, e_b, e_d)`, `e_d` the slice frame `frame`'s normal, or with the badge shown the third axis's rule's frame
/// ([`gesture_view`]; R-409 A3; R-451 B3; R-459 G6); `None` where `s < `[`DRAW_CUT`].
pub fn latent_normal(plane: &Plane, frame: &SliceFrame) -> Option<Latent> {
    let view = gesture_view(&View::framed(plane, Some(frame)), Touch::Slice, None);
    drawn_normal(&view).map(|n| lift(n, &view))
}

/// The edit moving `plane`'s centre `z₀` by `amount` along the drawn plane's normal; the basis, so the tilt and `γ`,
/// unchanged. Locked, `z₀` leaves the anchor along that line: an excursion, as a Slice centre slider's is. `None` where
/// the compass draws no plane (R-451 B11).
pub fn slice(plane: &Plane, frame: &SliceFrame, amount: f64) -> Option<SetField> {
    // Not merged with the slice leaf: the drawn normal is not always normal to the plane in 8D (`crate::dispatch`).
    latent_normal(plane, frame).map(|n| z0_edit(add(&plane.z0, amount, &n)))
}

/// The tilt edit turning `τ₁` by `d1` and `τ₂` by `d2` degrees, within their span, each into its target.
pub fn tilt(plane: &Plane, frame: &SliceFrame, d1: f64, d2: f64) -> SetField {
    let view = View::framed(plane, Some(frame));
    let mut to = Angles::read_framed(plane, frame);
    let (lo, hi) = tilt_range(view.map);
    to.tau1 = (to.tau1 + d1).clamp(lo, hi);
    to.tau2 = (to.tau2 + d2).clamp(lo, hi);
    dispatch::one(plane, Class::Tilt { from: view, to })
}

/// `plane` after `edits`, each on the plane the earlier leave.
pub fn after(plane: &Plane, edits: &[SetField]) -> Plane {
    let mut plane = plane.clone();
    for edit in edits {
        match &edit.edit {
            Edit::Sim(SimField::Z0(z0)) => plane.z0 = *z0,
            Edit::Sim(
                SimField::Basis { q1, q2 }
                | SimField::SliceFrame {
                    basis: Some((q1, q2)),
                    ..
                },
            ) => (plane.q1, plane.q2) = (*q1, *q2),
            _ => {}
        }
    }
    plane
}

/// The easing's factor for a frame of `dt` seconds: `1 − 0.0016^dt`, `dt` capped at [`EASE_DT_CAP`].
pub fn ease_factor(dt: f64) -> f64 {
    1.0 - EASE_BASE.powf(dt.clamp(0.0, EASE_DT_CAP))
}

/// `value` eased toward `target` by `k`; at it once within [`EASE_SNAP`].
pub fn ease(value: f64, target: f64, k: f64) -> f64 {
    let next = value + (target - value) * k;
    if (target - next).abs() <= EASE_SNAP {
        target
    } else {
        next
    }
}

/// `a − b` as an angle in `(−π, π]`.
pub fn turn_between(a: f64, b: f64) -> f64 {
    let d = (a - b).rem_euclid(std::f64::consts::TAU);
    if d > std::f64::consts::PI {
        d - std::f64::consts::TAU
    } else {
        d
    }
}

/// What the compass shows: the view and the point of `z₀` it draws, eased toward the plane's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shown {
    /// The view: its frame, scale, tilts and rotation.
    pub view: View,
    /// The point of `z₀` in the cube's frame, [`point_of`].
    pub point: P3,
}

impl Shown {
    /// What `plane`, read with the slice frame `frame`, shows at rest.
    pub fn of(plane: &Plane, frame: &SliceFrame) -> Self {
        let view = View::framed(plane, Some(frame));
        Self {
            view,
            point: point_of(&plane.z0, &view),
        }
    }

    /// The plane shown, on `target`: `View::basis`'s `(q₁, q₂)` of the view, and `target`'s `z₀` with its components
    /// on the frame set to the point's.
    pub fn plane(&self, target: &Plane) -> Plane {
        let (q1, q2) = self.view.basis();
        let mut z0 = target.z0;
        for (i, axis) in [self.view.a, self.view.b, self.view.d]
            .into_iter()
            .enumerate()
        {
            z0[axis] = self.point[i] * Z0_HALF_RANGE;
        }
        Plane { z0, q1, q2 }
    }

    /// `from` eased toward `to` over a frame of `dt` seconds (R-451 B4): the tilts, the rotation the short way round,
    /// and the point; the frame and the scale are `to`'s. From nothing, or across a change of frame, the targets
    /// included, it is `to`.
    pub fn eased(from: Option<Self>, to: Self, dt: f64) -> Self {
        let Some(from) = from else { return to };
        let (f, t) = (from.view, to.view);
        if (f.a, f.b, f.d, f.x, f.y) != (t.a, t.b, t.d, t.x, t.y) {
            return to;
        }
        let k = ease_factor(dt);
        let gamma = {
            let next = f.gamma + turn_between(t.gamma, f.gamma) * k;
            if turn_between(t.gamma, next).abs() <= EASE_SNAP {
                t.gamma
            } else {
                next
            }
        };
        Self {
            view: View {
                tau1: ease(f.tau1, t.tau1, k),
                tau2: ease(f.tau2, t.tau2, k),
                gamma,
                ..t
            },
            point: std::array::from_fn(|i| ease(from.point[i], to.point[i], k)),
        }
    }
}

/// The compass's own state: its mode, its view, its drag, what it shows and the keyboard's cell cursor. The GUI's,
/// never the engine's, never undoable (R-409 A5; R-452 C1).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Compass {
    /// Its mode, which its buttons show: Tilt by default.
    pub mode: Touch,
    /// Its view, which its view buttons show: Cube by default (R-452).
    pub view: CompassView,
    /// The keyboard's cell cursor in a grid view, `(i, j)` with `i < j`, while the compass is in interaction mode
    /// (R-452 C6).
    pub cursor: Option<(usize, usize)>,
    /// What the physical views differentiate (R-550).
    pub decoder: physical::Decoder,
    /// The figure point under the pointer, where the physical views take `J` while it is over the figure (R-452 C4).
    pub hover: Option<[f64; 2]>,
    /// The drag in progress.
    pub drag: Option<Drag>,
    /// The tilt whose slider or number box is held, this frame's (R-459): the Tilt section sets it.
    pub slider: Option<Gesture>,
    /// What it showed last frame, easing toward the plane.
    pub shown: Option<Shown>,
    /// Whether what it shows is still easing.
    pub moving: bool,
    /// Whether the focus is on the compass element itself, whose arrows change the readout: the column then keeps its
    /// end in view as the readout grows, until the wheel takes it away.
    pub at_element: bool,
}

impl Compass {
    /// The tilt being dragged, on the cube or on its slider (R-459).
    pub fn active(&self) -> Option<Gesture> {
        self.drag.and_then(|d| d.gesture()).or(self.slider)
    }
}

/// The arrows on the compass in interaction mode, by its view and mode. In the Cube view, in tilt mode ← → tilt `τ₁`
/// and ↑ ↓ `τ₂` by the `Tilt` step; in slice mode ↑ and → move the slice along the normal, ↓ and ← back, by the
/// `SliceNormal` step (REQ-GUI-184), and nothing where the compass draws no plane (R-451 B11). Shift's ×10 and Alt's
/// ×0.1 are in `adjust.times`, as everywhere (R-409 F3). In a grid view they move the cell cursor
/// ([`views::cursor_moved`]; R-452 C6), editing nothing.
pub fn adjust(adjust: &Adjust, sim: &SimConfig, scratch: &mut Scratch, out: &mut Out) {
    let (plane, frame) = (&sim.plane, &sim.slice.frame);
    match scratch.compass.view {
        CompassView::Cube => {}
        CompassView::Plucker | CompassView::Jacobi | CompassView::Shape => {
            if let Some(at) = scratch.compass.cursor {
                scratch.compass.cursor =
                    Some(views::cursor_moved(at, adjust.direction, adjust.times));
            }
            return;
        }
    }
    match scratch.compass.mode {
        Touch::Tilt => {
            let Base::Degrees(degrees) = StepKind::Tilt.base().times(adjust.times) else {
                unreachable!("the compass's tilt step is in degrees")
            };
            let (d1, d2) = match adjust.direction {
                Direction::Left | Direction::Right => (degrees, 0.0),
                Direction::Up | Direction::Down => (0.0, degrees),
            };
            if let Some(edit) = turned(sim, scratch, d1, d2) {
                out.edit(edit, Some(Touch::Tilt), scratch);
            }
        }
        Touch::Slice => {
            let Base::OfRange(fraction) = StepKind::SliceNormal.base().times(adjust.times) else {
                unreachable!("the compass's slice step is a fraction of the slice step's range")
            };
            let amount = fraction * 2.0 * Z0_HALF_RANGE;
            if let Some(edit) = slice(plane, frame, amount) {
                out.edit(edit, Some(Touch::Slice), scratch);
            }
        }
    }
}

/// Enter on the compass's control `id`, as its click: Tilt or Slice sets the mode, leaving the view; a view button sets
/// the view, leaving the mode (R-452 C1); the badge sets the Plücker view (R-459 G8).
pub fn activate(id: &str, scratch: &mut Scratch) {
    match id {
        COMPASS_TILT => scratch.compass.mode = Touch::Tilt,
        COMPASS_SLICE => scratch.compass.mode = Touch::Slice,
        COMPASS_BADGE => scratch.compass.view = CompassView::Plucker,
        _ => {
            if let Some(view) = CompassView::of_button(id) {
                scratch.compass.view = view;
            }
        }
    }
}

/// Before the keys run: names the compass in the breadcrumb by its view, "Compass › Plücker" in a grid view (R-452 C6),
/// and keeps the siblings the view shows (R-459 G9): in the Cube view H, V and D, the dropdowns those [`choices`] offers
/// and the third axis named by what it shows, then the badge while it is shown; in a grid view none, the cube not being
/// drawn. A focus on one that left moves to the view's button, or to D for the badge gone from the cube, in navigation
/// mode.
pub fn join(tree: &mut ScopeTree, compass: &Compass, sim: &SimConfig, focus: &mut Focus) {
    if let Some(scope) = tree.get_mut(COMPASS_VIEW) {
        scope.label = compass.view.breadcrumb();
    }
    let view = View::read(sim);
    let cube = compass.view == CompassView::Cube;
    let shows = third_axis(&view, compass.mode, compass.active());
    for (edge, id, entries) in AXIS_BUTTONS {
        if !cube {
            tree.remove(id);
            continue;
        }
        if tree.get(id).is_none() {
            let letter = match edge {
                Edge::H => "H",
                Edge::V => "V",
                Edge::D => shows.letter(),
            };
            tree.register(Some(COMPASS), Scope::menu(id, letter));
        }
        let want: Vec<ScopeId> = choices(&view, edge).iter().map(|&i| entries[i]).collect();
        if tree.children(Some(id)) != want {
            tree.remove_children(id);
            for &i in &choices(&view, edge) {
                tree.register(Some(id), Scope::control(entries[i], AXES[i]));
            }
        }
    }
    if let Some(scope) = tree.get_mut(COMPASS_D) {
        scope.label = shows.letter();
    }
    // The badge is the last sibling: it joins after D, and leaves with it in a grid view.
    if cube && badge_shown(&view) {
        if tree.get(COMPASS_BADGE).is_none() {
            tree.register(Some(COMPASS), Scope::control(COMPASS_BADGE, BADGE));
        }
    } else {
        tree.remove(COMPASS_BADGE);
    }
    let in_compass = focus.path.first().is_some_and(|f| f == COMPASS);
    if in_compass && tree.valid_prefix(&focus.path) < focus.path.len() {
        let landing = views::VIEWS
            .iter()
            .find(|(v, _, _)| !cube && *v == compass.view)
            .map_or(COMPASS_D, |(_, id, _)| *id);
        focus.path = vec![COMPASS.to_owned(), landing.to_owned()];
        focus.mode = KeyMode::Navigation;
    }
}

/// Whether `focus` is on the compass itself in interaction mode.
pub fn interacting(focus: &Focus) -> bool {
    focus.mode == KeyMode::Interaction && focus.path.last().is_some_and(|id| id == COMPASS_VIEW)
}

/// The latent point a physical view reads, its grid and its readout alike (R-550 J2).
fn read_at(sim: &SimConfig, compass: &Compass) -> engine::contract::sim_config::Latent {
    physical::latent_point(&sim.plane, compass.hover)
}

/// The view's pushforward of `sim`'s plane in `set`, at the latent point the view reads (R-550).
pub fn pushed(sim: &SimConfig, compass: &Compass, set: physical::Set) -> physical::Pushforward {
    let at = read_at(sim, compass);
    let j = physical::latent_jacobian(&compass.decoder, set, &sim.links, &at);
    physical::pushforward(&j, &sim.plane)
}

/// Follows the keyboard after its keys ran: in a grid view, interaction mode on the compass puts the cell cursor on the
/// dominant cell, or the first upper cell when none is, and keeps it there as the arrows move it; leaving interaction
/// mode, or the view, takes it away (R-452 C6).
pub fn follow_focus(focus: &Focus, sim: &SimConfig, compass: &mut Compass) {
    compass.at_element = focus.path.last().is_some_and(|id| id == COMPASS_VIEW);
    if !interacting(focus) || compass.view == CompassView::Cube {
        compass.cursor = None;
    } else if compass.cursor.is_none() {
        let grid = match compass.view.physical() {
            Some(set) => pushed(sim, compass, set).grid,
            None => views::plucker(&sim.plane),
        };
        compass.cursor = Some(views::cursor_start(&grid));
    }
}

/// The steer to cell `(i, j)` in the physical view `set`, as a click or Space asks: its edit, or its refusal logged.
fn steer_physical(
    set: physical::Set,
    sim: &SimConfig,
    (i, j): (usize, usize),
    scratch: &mut Scratch,
    out: &mut Out,
) {
    match physical::steer_on(&scratch.compass.decoder, set, sim, i, j) {
        Some(Ok(edit)) => out.edit(edit, None, scratch),
        Some(Err(why)) => out.refusals.push(physical::refusal_line(set, i, j, why)),
        None => {}
    }
}

/// Space on the compass in a grid view's interaction mode: the steer to the cell cursor, as a click on its cell (R-452
/// C6). Nothing in navigation mode or in the Cube view.
pub fn space(focus: &Focus, sim: &SimConfig, scratch: &mut Scratch, out: &mut Out) {
    let view = scratch.compass.view;
    if !interacting(focus) || view == CompassView::Cube {
        return;
    }
    let Some((i, j)) = scratch.compass.cursor else {
        return;
    };
    match view.physical() {
        Some(set) => steer_physical(set, sim, (i, j), scratch, out),
        None => {
            if let Some(edit) = views::steer_on(sim, i, j) {
                out.edit(edit, None, scratch);
            }
        }
    }
}

/// The compass's margin, in points (a look choice, R-390).
pub const MARGIN: f32 = 12.0;
/// The gap between the pole's line and the degenerate message under a physical grid, in points (a look choice, R-390).
pub const UNDER_GRID_GAP: f32 = 2.0;
/// The width of the bar beside the column while it scrolls, in points (a look choice, R-390).
pub const COLUMN_BAR: f32 = 6.0;
/// How far the column stops short of the panel's foot, in points (a look choice, R-390): less than [`MARGIN`], so the
/// physical help, which ends 10 above the foot at the artboard's window, fits there with no bar and no narrower wrap.
pub const COLUMN_FOOT: f32 = 4.0;

/// The cube's square in the compass's `rect`: at its top left inside the margin, as tall as the margin leaves, at most
/// half its width, a whole number of points, so the reference renders at its size (applied per R-369).
pub fn square(rect: Rect) -> Rect {
    let side = (rect.height() - 2.0 * MARGIN)
        .min(rect.width() * 0.5)
        .floor();
    Rect::from_min_size(rect.min + vec2(MARGIN, MARGIN), vec2(side, side))
}

/// What the compass in `rect` draws for `sim`, from what `compass` shows: the drawing [`show`] paints and the capture
/// records. The cube eases toward `sim`'s plane; the readout reads `sim`'s, the target the contract holds (R-451 B4,
/// R-465 N1).
pub fn current(rect: Rect, sim: &SimConfig, compass: &Compass) -> Drawing {
    let shown = compass
        .shown
        .unwrap_or_else(|| Shown::of(&sim.plane, &sim.slice.frame));
    let plane = shown.plane(&sim.plane);
    let target = View::read(sim);
    let active = compass.active();
    let mut drawn = drawing_of(
        square(rect),
        &plane,
        &shown.view,
        &target,
        compass.mode,
        active,
        &sim.lock,
    );
    drawn.readout = readout_active(&sim.plane.z0, &target, compass.mode, active);
    drawn.axes = axes_lines(&target, &sim.plane.q1, &sim.plane.q2);
    if let Some(chart) = engine::computed_axes::chart::ChartAxes::of(sim) {
        name_chart_axes(&mut drawn, chart.names);
    }
    drawn
}

/// On a registered chart the screen's H and V are the chart's own axes, `names`, not the latent plane's: the edges'
/// labels and the readout's component lines name them.
pub fn name_chart_axes(drawn: &mut Drawing, names: [&str; 2]) {
    // The labels are Width, Depth, Height ([`labels_showing`]): Width is H, Height is V.
    for (k, letter, name) in [(0, "H", names[0]), (2, "V", names[1])] {
        if let Some(label) = drawn.labels.get_mut(k) {
            label.text = format!("{letter} {name}");
        }
    }
    for line in &mut drawn.axes {
        for (letter, name) in [("H", names[0]), ("V", names[1])] {
            if line.starts_with(&format!("{letter} = ")) {
                *line = format!("{letter} = {name}");
            }
        }
    }
}

/// Takes the compass's drag in `rect` this frame and sends its edit to `out`, where the pointer's moves this frame move
/// the drag's targets. It runs before anything showing the plane is drawn, so the Manifold view's sliders, the readout
/// and the snapshot all read the drag's target in the frame the pointer moves (REQ-GUI-206); [`show`] then draws the
/// compass.
pub fn take(ui: &Ui, rect: Rect, sim: &SimConfig, scratch: &mut Scratch, out: &mut Out) {
    let square = square(rect);
    // In a grid view a drag does nothing (R-452 C1): the cube takes none.
    if scratch.compass.view == CompassView::Cube {
        let response = ui
            .interact(square, egui::Id::new("compass cube"), Sense::drag())
            .on_hover_text(cube_tip(scratch.compass.mode));
        if response.drag_started() {
            let now = out.now(sim);
            let mut drag = Drag::start(scratch.compass.mode, &now.plane, &now.slice.frame);
            if scratch.charts.tilting(&now).is_some() {
                // A chart saved at a tilt: the drag starts from its own angles, the frame's.
                let own = saved_tilt::angles(&now);
                drag.from = (own.tau1, own.tau2);
                drag.tau = drag.from;
                drag.range = tilt_range(now.slice.frame.tilt_map);
            }
            scratch.compass.drag = Some(drag.pinned(&now.plane, &now.lock));
        }
        // The frame's one edit, the pointer's moves this frame summed: sent when they move the drag's targets (R-458
        // F1, F3). It folds onto the state as it stands, the snapshot with the frame's sends before it ([`Out::now`]):
        // the tilt step or the slice step by what the targets moved this frame, the compass's own step routes, so an
        // edit made during the drag, a zoom, a key's tilt, is kept, not undone by the drag's next frame. It turns about
        // the plane's point at the pin when the drag began ([`Drag::pivot_under`]), which a pan or a centre on pin made
        // during the drag carries with the pin: the frames' turns then add up to the whole drag's, however the pointer's travel is split into frames, and a drag from a corner, where the anchor
        // has no chart point, passes as free. The plan is unclear here; chose the compass's drag as the drag that folded
        // on its press state, because the figure's drag already pans by each frame's travel on the snapshot.
        if let Some(mut drag) = scratch.compass.drag {
            let was = drag;
            let moves = response.drag_delta() != Vec2::ZERO;
            if moves {
                drag.moved(response.drag_delta(), square);
            }
            scratch.compass.drag = Some(drag);
            if drag != was {
                let now = out.now(sim);
                let (plane, frame) = (&now.plane, &now.slice.frame);
                let edit = match drag.mode {
                    Touch::Tilt => turned(
                        &now,
                        scratch,
                        drag.tau.0 - was.tau.0,
                        drag.tau.1 - was.tau.1,
                    ),
                    Touch::Slice => slice(plane, frame, drag.amount - was.amount),
                };
                if let Some(edit) = edit {
                    let pivot = drag.pivot_under(plane, &now.lock);
                    out.command(turned_about(edit, plane, pivot), drag.mode, scratch);
                }
            }
        }
        if response.drag_stopped() {
            scratch.compass.drag = None;
        }
    } else {
        scratch.compass.drag = None;
    }
}

/// The cube's hover tip in `mode`: how its drag moves the plane.
pub fn cube_tip(mode: Touch) -> &'static str {
    match mode {
        Touch::Tilt => HINT_TILT,
        Touch::Slice => HINT_SLICE,
    }
}

/// Draws the compass in `rect`, `sim` the state the frame's sends leave ([`Out::now`]), the edit [`take`] sent this
/// frame among them, and takes its buttons' clicks: the Cube
/// view's cube, or the Plücker view's grid, its position readout and its cells' clicks, or the Jacobi and Shape views'
/// grid, what it says under it and its cells' clicks; beside it the title, the Tilt and Slice buttons, the view buttons, each
/// grid view's help its button's hover tip, and the view's readout. That column never leaves the panel: past its foot it
/// scrolls, by the wheel or the bar, which is drawn while there is more, and a button the focus moves to comes into view
/// (`keys`), as a window's sections do. The focus moving to the compass element scrolls the column to its end, so the
/// keys reach the readout they change.
pub fn show(
    ui: &mut Ui,
    rect: Rect,
    sim: &SimConfig,
    keys: &mut Keys<'_>,
    scratch: &mut Scratch,
    out: &mut Out,
) {
    let visuals = ui.visuals().clone();
    ui.painter().rect_filled(rect, 0.0, visuals.panel_fill);
    ui.painter().rect_stroke(
        rect,
        0.0,
        visuals.widgets.noninteractive.bg_stroke,
        egui::StrokeKind::Inside,
    );
    keys.keyboard.place(COMPASS, rect);
    let square = square(rect);
    keys.keyboard.place(COMPASS_VIEW, square);
    let (plane, frame) = (&sim.plane, &sim.slice.frame);
    let view = scratch.compass.view;
    let target = Shown::of(plane, frame);
    let dt = ui.input(|i| f64::from(i.unstable_dt));
    let shown = Shown::eased(scratch.compass.shown, target, dt);
    scratch.compass.shown = Some(shown);
    scratch.compass.moving = shown != target;
    if scratch.compass.moving {
        crate::pace::next_frame(ui.ctx());
    }
    let painter = ui.painter_at(rect);
    let (readout, axes) = match view {
        CompassView::Cube => {
            // The readout reads the frame's target: `sim`, the plane as this frame's edits leave it.
            let drawing = current(rect, sim, &scratch.compass);
            axis_buttons(ui, &drawing, sim, keys.keyboard, scratch, out);
            paint(&painter, &visuals, &drawing);
            if drawing.badge {
                let badge = ui.put(
                    badge_rect(square),
                    Button::new(RichText::new(BADGE).small()),
                );
                keys.keyboard.place_widget(COMPASS_BADGE, &badge);
                if badge.clicked() {
                    scratch.compass.view = CompassView::Plucker;
                }
            }
            (drawing.readout, drawing.axes)
        }
        CompassView::Plucker => {
            let read = View::read(sim);
            let drawing =
                views::plucker_drawing_with(square, plane, read.d, scratch.compass.cursor);
            views::paint_plucker(&painter, &visuals, &drawing);
            cells(ui, &drawing, sim, scratch, out);
            (vec![drawing.readout], Vec::new())
        }
        CompassView::Jacobi | CompassView::Shape => {
            let set = view.physical().expect("a physical view");
            let push = pushed(sim, &scratch.compass, set);
            let place = views::GridPlace::fit(square);
            if push.degenerate {
                views::paint_empty_cells(&painter, &visuals, place, scratch.compass.cursor);
            } else {
                views::paint_cells(
                    &painter,
                    &visuals,
                    place,
                    &push.grid,
                    views::dominant(&push.grid),
                    scratch.compass.cursor,
                );
            }
            for (k, name) in set.names().iter().enumerate() {
                views::paint_edge_names(&painter, &visuals, place, k, name);
            }
            physical_cells(ui, place, set, &push, sim, scratch, out);
            let decoder = &scratch.compass.decoder;
            let at_pole =
                physical::at_pole(decoder, set, &sim.links, &read_at(sim, &scratch.compass));
            under_grid(ui, square, place, at_pole, push.degenerate);
            let lines = vec![physical::readout(set, &push)];
            (lines, Vec::new())
        }
    };
    let text = Rect::from_min_max(
        pos2(square.max.x + MARGIN, rect.min.y + MARGIN),
        rect.max - vec2(MARGIN, COLUMN_FOOT),
    );
    let mut column = ui.new_child(UiBuilder::new().max_rect(text));
    // A scroll area clips its cross axis to its parent's clip, here the whole window.
    column.shrink_clip_rect(rect);
    column.spacing_mut().item_spacing.y = 4.0;
    column.spacing_mut().scroll = egui::style::ScrollStyle {
        floating: false,
        bar_width: COLUMN_BAR,
        ..egui::style::ScrollStyle::thin()
    };
    let (active, normal) = (
        third_axis(
            &View::read(sim),
            scratch.compass.mode,
            scratch.compass.active(),
        )
        .gesture(),
        AXES[View::read(sim).d],
    );
    egui::ScrollArea::vertical()
        .id_salt("compass column")
        .auto_shrink([false, true])
        .min_scrolled_height(0.0)
        .stick_to_bottom(scratch.compass.at_element)
        .scroll_source(
            egui::scroll_area::ScrollSource::SCROLL_BAR
                | egui::scroll_area::ScrollSource::MOUSE_WHEEL,
        )
        .show(&mut column, |column| {
            column.label(RichText::new(TITLE).heading());
            column.horizontal(|ui| {
                for (mode, id, label) in [
                    (Touch::Tilt, COMPASS_TILT, TILT_BUTTON),
                    (Touch::Slice, COMPASS_SLICE, SLICE_BUTTON),
                ] {
                    let button = ui.selectable_label(scratch.compass.mode == mode, label);
                    keys.place(id, &button);
                    if button.clicked() {
                        scratch.compass.mode = mode;
                    }
                }
            });
            column.horizontal_wrapped(|ui| {
                for (view, id, label) in views::VIEWS {
                    let button = ui.selectable_label(scratch.compass.view == view, label);
                    let button = match view.help() {
                        Some(help) => button.on_hover_text(help),
                        None => button,
                    };
                    keys.place(id, &button);
                    if button.clicked() {
                        scratch.compass.view = view;
                    }
                }
            });
            for line in &readout {
                let job = readout_line(column, &visuals, line, active, normal);
                column.label(job);
            }
            if keys.focused.as_deref() == Some(COMPASS_VIEW) {
                column.scroll_to_cursor(Some(egui::Align::BOTTOM));
            }
            for line in &axes {
                column.label(RichText::new(line).small());
            }
        });
}

/// What a physical view says under its grid, in the band the Plücker view's position readout takes, so neither pushes
/// the column's help out of the panel: the pole's line, then the message of a degenerate pushforward.
fn under_grid(ui: &mut Ui, square: Rect, place: views::GridPlace, at_pole: bool, degenerate: bool) {
    let band = Rect::from_min_max(
        pos2(square.min.x, place.rect().max.y + views::GAUGE_GAP),
        square.max,
    );
    let mut under = ui.new_child(UiBuilder::new().max_rect(band));
    under.spacing_mut().item_spacing.y = UNDER_GRID_GAP;
    if at_pole {
        under.label(RichText::new(physical::POLE_LINE).monospace().small());
    }
    if degenerate {
        under.label(RichText::new(physical::DEGENERATE).size(LABEL_SIZE).weak());
    }
}

/// `line` of the readout as it is laid out: the part that is the third axis's in the active gesture's colour, the rest
/// the theme's text colour (R-459 G7).
fn readout_line(
    ui: &Ui,
    visuals: &egui::Visuals,
    line: &str,
    active: Gesture,
    normal: &str,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    for (part, on) in line_parts(line, active, normal) {
        let mut text = RichText::new(part).monospace().small();
        if on {
            text = text.color(active.colour(visuals));
        }
        text.append_to(
            &mut job,
            ui.style(),
            egui::FontSelection::Default,
            egui::Align::Center,
        );
    }
    job
}

/// The badge's rect in the cube's `square`: its top-right corner, clear of the drawing (R-459 G8).
pub fn badge_rect(square: Rect) -> Rect {
    Rect::from_min_size(square.right_top() - vec2(BADGE_SIZE.x, 0.0), BADGE_SIZE)
}

/// The axis buttons on `drawing`'s three edges (R-459 G1, G2): each a button under its label, which [`paint`] paints over
/// it, opening its dropdown; a pick is one edit ([`pick_edit`]).
fn axis_buttons(
    ui: &mut Ui,
    drawing: &Drawing,
    sim: &SimConfig,
    keyboard: &mut Keyboard,
    scratch: &mut Scratch,
    out: &mut Out,
) {
    let view = View::read(sim);
    // The labels are in the edges' order, Width, Depth, Height: H, D, V.
    for ((edge, id, entries), label) in
        AXIS_BUTTONS
            .into_iter()
            .zip([&drawing.labels[0], &drawing.labels[2], &drawing.labels[1]])
    {
        let width = ui
            .painter()
            .layout_no_wrap(
                label.text.clone(),
                egui::FontId::proportional(LABEL_SIZE),
                Color32::PLACEHOLDER,
            )
            .size()
            .x;
        let rect = Rect::from_center_size(
            label.at,
            vec2(
                width + 2.0 * AXIS_BUTTON_PAD,
                LABEL_SIZE + 2.0 * AXIS_BUTTON_PAD,
            ),
        );
        let button = ui
            .interact(rect, egui::Id::new(id), Sense::click())
            .on_hover_text("choose this axis's dimension");
        let text = label.text.clone();
        button.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, text.clone())
        });
        let style = ui.style().interact(&button);
        ui.painter().rect(
            rect,
            style.corner_radius,
            style.weak_bg_fill,
            style.bg_stroke,
            egui::StrokeKind::Inside,
        );
        keyboard.place_widget(id, &button);
        let shown = match edge {
            Edge::H => view.a,
            Edge::V => view.b,
            Edge::D => drawing.third.dimension(&view),
        };
        let mut picked = shown;
        Popup::menu(&button).show(|ui| {
            for to in choices(&view, edge) {
                let entry = ui.selectable_value(&mut picked, to, AXES[to]);
                keyboard.place_widget(entries[to], &entry);
            }
        });
        close_under_console(&button, scratch.console_top);
        if picked != shown {
            if let Some(edit) = pick_on(sim, scratch, edge, picked, drawing.third) {
                out.edit(edit, None, scratch);
            }
        }
    }
}

/// The Plücker view's upper cells as widgets: each shows its names and value on hover, as egui's tooltip beside the
/// compass (R-452 C2), and a click on one steers the slice to its coordinate plane (C5).
fn cells(
    ui: &mut Ui,
    drawing: &views::PluckerDrawing,
    sim: &SimConfig,
    scratch: &mut Scratch,
    out: &mut Out,
) {
    for (i, j) in views::upper() {
        let cell = ui
            .interact(
                drawing.place.cell_rect(i, j),
                egui::Id::new(("plucker cell", i, j)),
                Sense::click(),
            )
            .on_hover_text(views::hover_text(&drawing.grid, i, j));
        if cell.clicked() {
            if let Some(edit) = views::steer_on(sim, i, j) {
                out.edit(edit, None, scratch);
            }
        }
    }
}

/// A physical view's upper cells as widgets: each shows its names and value on hover, and a click on one steers the slice
/// to its latent preimage, or refuses and logs why (REQ-GUI-200).
fn physical_cells(
    ui: &mut Ui,
    place: views::GridPlace,
    set: physical::Set,
    push: &physical::Pushforward,
    sim: &SimConfig,
    scratch: &mut Scratch,
    out: &mut Out,
) {
    for (i, j) in views::upper() {
        let cell = ui
            .interact(
                place.cell_rect(i, j),
                egui::Id::new(("physical cell", i, j)),
                Sense::click(),
            )
            .on_hover_text(physical::hover_text(set, &push.grid, i, j));
        if cell.clicked() {
            steer_physical(set, sim, (i, j), scratch, out);
        }
    }
}

/// `drawing` of the compass's `square` as the capture records it (R-451 B8): the square's top left (`origin`) and
/// size in points, then positions in points from its top left, the cube's points in its frame.
pub fn record(drawing: &Drawing, square: Rect) -> serde_json::Value {
    let iso = drawing.iso;
    let (ox, oy) = (f64::from(square.min.x), f64::from(square.min.y));
    let rel = |p: P3| {
        let [x, y] = iso.at64(p);
        [x - ox, y - oy]
    };
    let rel_pos = |p: Pos2| [f64::from(p.x) - ox, f64::from(p.y) - oy];
    let items: Vec<serde_json::Value> = drawing
        .items
        .iter()
        .map(|item| match item {
            Item::Edge {
                from,
                to,
                opacity,
                width,
            } => serde_json::json!({
                "edge": [from, to],
                "screen": [rel(*from), rel(*to)],
                "opacity": opacity,
                "width": width,
            }),
            Item::Slice => serde_json::json!({
                "slice": drawing.slice.as_ref().map(|s| s.key),
            }),
        })
        .collect();
    let labels = |labels: &[Label]| -> Vec<serde_json::Value> {
        labels
            .iter()
            .map(|l| serde_json::json!({ "text": l.text, "at": rel_pos(l.at) }))
            .collect()
    };
    let points = drawing
        .slice
        .as_ref()
        .map(|s| s.points.clone())
        .unwrap_or_default();
    serde_json::json!({
        "origin": [ox, oy],
        "square": [square.width(), square.height()],
        "s": iso.s,
        "centre": [iso.cx - ox, iso.cy - oy],
        "corners": CORNERS.iter().map(|c| rel(*c)).collect::<Vec<_>>(),
        "items": items,
        "polygon": points,
        "polygon_screen": points.iter().map(|p| rel(*p)).collect::<Vec<_>>(),
        "fill": points.len() >= 3,
        "grid": drawing.slice.as_ref().map_or(0, |s| s.grid.len()),
        "labels": labels(&drawing.labels),
        "numbers": labels(&drawing.numbers),
        "readout": drawing.readout,
        "axes": drawing.axes,
        "pin": drawing.pin.map(rel),
        "badge": drawing.badge,
    })
}
