//! The left panel, "Manifold view": ONE group (render_gui_spec §G2; GUI_DESIGN_NOTES § "01 Explore"; 01_main.png;
//! R-390, ORDER item 3). Chart, Navigate with the depth readout, its precision warning and the lock, Slice centre and
//! Tilt, top to bottom, are one thing: how you view the manifold (named "Centre z₀" and "Slice & tilt" before R-457).
//! Navigate, Slice centre and Tilt each have a reset, returning the section to the chart preset's own values (`reset`).
//! Every edit is a `SetField` on `z₀`, on the basis `q₁, q₂`, on the slice frame or on the lock: navigation is chart
//! construction, with no camera (§G1; chart_decoder_contract Part 4). The panel reads the snapshot and keeps nothing of
//! the state itself.
//!
//! The chart is the affine slice `z(s,t) = z₀ + (2s−1) q₁ + (2t−1) q₂` (chart_decoder_contract Part 3). The panel reads
//! it in a preset's frame: the two axes the preset is named by, `e_a` and `e_b`, and the slice frame's three hidden
//! dimensions (gui_state_contract §2; R-457): the slice normal `e_d`, the dimension the slice moves through, and the
//! targets `e_X` and `e_Y` the tilts turn into. In that frame `q₁ = σ (cos γ u₁ + sin γ u₂)` and
//! `q₂ = σ (−sin γ u₁ + cos γ u₂)`, with `u₁ = cos τ₁ e_a + sin τ₁ e_X` and `u₂ = cos τ₂ e_b + sin τ₂ e_Y`: the scale `σ`
//! (the zoom is `−log₂ σ`), the tilts `τ₁`, `τ₂`, each toward its own target (Part 4, "Tilt"), and the in-plane
//! rotation `γ`. With `X = Y = d`, the frame's defaults, it is the map the panel had before R-457 exactly. The move
//! along the normal is `z₀`'s component on `e_d`, the Slice centre slider of that dimension (Part 4, "Slice").
//! [`View::read`] reads them off the basis and [`View::basis`] writes them back, so each slider is one basis edit.
//!
//! The panel's layout is fixed: each section takes a share of the panel by its rows ([`sections`]), so the keyboard's
//! ring on a section (TASK-M6-25) and the controls inside it agree at any window size.

pub mod centre;
pub mod chart;
pub mod curved_tilt;
pub mod depth;
pub mod lock;
pub mod navigate;
pub mod reset;
pub mod saved;
pub mod saved_tilt;
pub mod tilt;

use eframe::egui::{
    self, pos2, vec2, Align, Button, Label, Layout as EguiLayout, Rect, Response, RichText, Ui,
    UiBuilder,
};
use engine::contract::set_field::{Edit, SetField, SimField};
use engine::contract::sim_config::{
    ChartId, Latent, Lock, Plane, SimConfig, SliceFrame, TiltMap, LATENT_DIM,
};
use engine::contract::snapshot::Snapshot;
use engine::contract::view_ui::Window;
use engine::exact;

use crate::dispatch::{self, Class};
use crate::explore::compass::{self, Compass};
use crate::keyboard::scopes::{Adjust, Base, Scope, ScopeId, ScopeTree};
use crate::keyboard::Keyboard;

/// The eight controls' short names, in chart_decoder_contract Part 2's block order (render_gui_spec §G2's "Slice
/// centre: eight sliders").
pub const AXES: [&str; LATENT_DIM] = ["z_α", "z_β", "z_q0", "z_q1", "z_q2", "z_q3", "z_μ1", "z_μ2"];

/// The affine presets, each the pair of axes it is named by (§G2: "named by its axes, never a nickname"). Placeholder
/// content on the mock (R-390): the preset names on the real engine are REQ-GUI-082's, TASK-M8-06's. The last,
/// `z_q3 × z_μ1`, holds the default slice normal `z_q3`, as `tilt_targets` needs one (applied per R-369, REQ-GUI-205).
pub const PRESETS: [(usize, usize); 6] = [(0, 1), (2, 3), (4, 5), (6, 7), (0, 6), (5, 6)];

/// A chart preset's home values (render_gui_spec §G2, §G7; R-466, REQ-GUI-224): what the resets and Home read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PresetHome {
    /// The base point: a value for each of the eight latent coordinates. The preset's home view has `z₀` here.
    pub base: Latent,
    /// The window `σ_h`: the scale at which the zoom row reads × 1.00.
    pub window: f64,
}

impl PresetHome {
    /// The centre `(u, v)` of the preset on the axes `(a, b)`: the base point's coordinates on them (§G2).
    pub fn centre(&self, a: usize, b: usize) -> (f64, f64) {
        (self.base[a], self.base[b])
    }
}

/// The base point of 01_main.png's system, which five of the mock's presets share.
const ARTBOARD: PresetHome = PresetHome {
    base: crate::defaults::Z0,
    window: 1.0,
};

/// Each of [`PRESETS`]' home values, by its index there: §G7's table, placeholder content on the mock (R-390). The first
/// is the mock's starting view, so it opens at home. The second has home values of its own. The first, `z_α × z_β`, runs
/// along `z_β`: an affine plane in the periodic link's coordinates, `σ_h` in radians.
pub const PRESET_HOMES: [PresetHome; 6] = [
    ARTBOARD,
    PresetHome {
        base: [
            0.250,
            0.3847173352672657,
            0.125,
            -0.250,
            0.0625,
            0.375,
            0.250,
            -0.125,
        ],
        window: 0.5,
    },
    ARTBOARD,
    ARTBOARD,
    ARTBOARD,
    ARTBOARD,
];

/// The default slice normal and tilt target, the slice axis: `z_q3`, as 01_main.png's compass names its depth axis
/// (applied per R-369: the direction library is TASK-M8-07's), or the first axis the preset leaves hidden when the
/// preset shows `z_q3` (gui_state_contract §2's default for the slice frame).
pub const SLICE_AXIS: usize = engine::contract::sim_config::Z_Q3 as usize;

/// The span of a `z₀` slider: `[−1, 1]`, the signed, centred plane of Part 3; locked, the span is re-based to the
/// anchor, `anchor ± 1` (a look choice, R-390).
pub const Z0_HALF_RANGE: f64 = 1.0;
/// The span a basis component's field is stepped across by the keyboard's bounded step (a look choice, R-390).
pub const Q_HALF_RANGE: f64 = 1.0;
/// The span of the zoom row's slider in `−log₂ σ` (a look choice): four octaves out, forty-eight in. The slider
/// takes it through [`View::zoom_row_range`], so it covers the same `σ` span under every preset. It is a span, never a
/// clamp: every other route to the zoom, the row's box included, reaches any zoom.
pub const ZOOM_RANGE: (f64, f64) = (-4.0, 48.0);

/// Manifold view's sub-scopes (render_gui_spec §G3), in order, with their ids.
pub const CHART: ScopeId = "chart";
/// Navigate.
pub const NAVIGATE: ScopeId = "navigate";
/// Slice centre (named "Centre z₀" before R-457).
pub const SLICE_CENTRE: ScopeId = "slice_centre";
/// Tilt (named "Slice & tilt" before R-457).
pub const TILT: ScopeId = "tilt";

/// The preset selector.
pub const PRESET: ScopeId = "chart_preset";
/// `q₁`'s edit button, its components under it.
pub const Q1_EDIT: ScopeId = "chart_q1";
/// `q₂`'s edit button.
pub const Q2_EDIT: ScopeId = "chart_q2";
/// Chart builder…, which opens its window (render_gui_spec §G7).
pub const BUILDER: ScopeId = "chart_builder";
/// The Links row's Decoder…, which opens the Decoder window (render_gui_spec §G7a).
pub const DECODER: ScopeId = "chart_decoder";
/// `q₁`'s eight components, under its edit button.
pub const Q1_COMPONENTS: [ScopeId; LATENT_DIM] = [
    "q1_0", "q1_1", "q1_2", "q1_3", "q1_4", "q1_5", "q1_6", "q1_7",
];
/// `q₂`'s eight components.
pub const Q2_COMPONENTS: [ScopeId; LATENT_DIM] = [
    "q2_0", "q2_1", "q2_2", "q2_3", "q2_4", "q2_5", "q2_6", "q2_7",
];
/// The centre `u`.
pub const CENTRE_U: ScopeId = "centre_u";
/// The centre `v`.
pub const CENTRE_V: ScopeId = "centre_v";
/// The zoom, in log₂.
pub const ZOOM: ScopeId = "zoom";
/// The lock badge's unlock.
pub const UNLOCK: ScopeId = "lock_unlock";
/// The lock badge's open in Inspector.
pub const OPEN_INSPECTOR: ScopeId = "lock_inspector";
/// The lock badge's centre on pin (render_gui_spec §G4).
pub const CENTRE_ON_PIN: ScopeId = "lock_centre_on_pin";
/// The setting Centre on pin when locking, beside the anchor.
pub const CENTRE_ON_PIN_SETTING: ScopeId = "lock_centre_on_pin_setting";
/// Navigate's reset, the last element of its sub-scope (R-466 K6).
pub const RESET_NAVIGATE: ScopeId = "reset_navigate";
/// Slice centre's eight sliders.
pub const SLIDERS: [ScopeId; LATENT_DIM] = [
    "slice_centre_0",
    "slice_centre_1",
    "slice_centre_2",
    "slice_centre_3",
    "slice_centre_4",
    "slice_centre_5",
    "slice_centre_6",
    "slice_centre_7",
];
/// Slice centre's reset, the last element of its sub-scope (R-466 K6).
pub const RESET_SLICE_CENTRE: ScopeId = "reset_slice_centre";
/// The tilt `τ₁`.
pub const TAU1: ScopeId = "tau1";
/// `τ₁`'s target dropdown, "tilt τ₁ into \[X\]" (R-457 E5): a menu, its entries the dimensions it offers.
pub const TILT_X: ScopeId = "tilt_x";
/// The tilt `τ₂`.
pub const TAU2: ScopeId = "tau2";
/// `τ₂`'s target dropdown, "tilt τ₂ into \[Y\]".
pub const TILT_Y: ScopeId = "tilt_y";
/// The rotation `γ`.
pub const GAMMA: ScopeId = "gamma";
/// The tilt map's radio "Tip as sheet", after `γ`.
pub const TILT_MAP_SHEET: ScopeId = "tilt_map_sheet";
/// The tilt map's radio "Lean each axis".
pub const TILT_MAP_LEAN: ScopeId = "tilt_map_lean";
/// Tilt's reset, the last element of its sub-scope (R-466 K6).
pub const RESET_TILT: ScopeId = "reset_tilt";
/// `τ₁`'s dropdown's entries, one per latent dimension; it holds the six [`target_choices`] offers.
pub const TILT_X_ENTRIES: [ScopeId; LATENT_DIM] = [
    "tilt_x_0", "tilt_x_1", "tilt_x_2", "tilt_x_3", "tilt_x_4", "tilt_x_5", "tilt_x_6", "tilt_x_7",
];
/// `τ₂`'s dropdown's entries.
pub const TILT_Y_ENTRIES: [ScopeId; LATENT_DIM] = [
    "tilt_y_0", "tilt_y_1", "tilt_y_2", "tilt_y_3", "tilt_y_4", "tilt_y_5", "tilt_y_6", "tilt_y_7",
];

/// The rows each section takes, header included: Chart 6 (with the Links row); Navigate 7 (centre, zoom, depth, precision, the lock badge
/// and its anchor); Slice centre 9; Tilt 7 (`τ₁` and its target, `τ₂` and its target, `γ`, the tilt map).
pub const SECTION_ROWS: [usize; 4] = [6, 7, 9, 7];
/// The height the Manifold view's title takes above its sections, in points.
pub const TITLE_H: f32 = 28.0;
/// The gap between the sections, in points.
pub const SECTION_GAP: f32 = 6.0;
/// The panel's margin, in points.
pub const MARGIN: f32 = 12.0;
/// The tallest a row grows, in points, when the panel has room.
pub const MAX_ROW_H: f32 = 22.0;

/// The height of one row in `panel`.
pub fn row_height(panel: Rect) -> f32 {
    let body = panel.shrink(MARGIN);
    let rows: usize = SECTION_ROWS.iter().sum();
    let free = body.height() - TITLE_H - 3.0 * SECTION_GAP;
    (free / rows as f32).clamp(0.0, MAX_ROW_H)
}

/// The sections' rects in `panel`, top to bottom: Chart, Navigate, Slice centre, Tilt, each as tall as its rows.
pub fn sections(panel: Rect) -> [Rect; 4] {
    let body = panel.shrink(MARGIN);
    let h = row_height(panel);
    let mut y = body.min.y + TITLE_H;
    std::array::from_fn(|i| {
        let rect = Rect::from_min_size(
            pos2(body.min.x, y),
            vec2(body.width(), h * SECTION_ROWS[i] as f32),
        );
        y = rect.max.y + SECTION_GAP;
        rect
    })
}

/// Row `i` of `section`, `h` tall.
pub fn row(section: Rect, h: f32, i: usize) -> Rect {
    Rect::from_min_size(
        pos2(section.min.x, section.min.y + h * i as f32),
        vec2(section.width(), h),
    )
}

/// A child `Ui` laid out left to right in `rect`, its widgets centred on the row.
pub fn row_ui(ui: &mut Ui, rect: Rect) -> Ui {
    ui.new_child(
        UiBuilder::new()
            .max_rect(rect)
            .layout(EguiLayout::left_to_right(Align::Center)),
    )
}

/// Joins the panel's controls to `tree`, under the four sub-scopes, in the order they are drawn, with the rows the
/// figure's and the compass's own keys add to the `?` overlay. Idempotent: the panel joins when it is first drawn.
pub fn join(tree: &mut ScopeTree) {
    use crate::keyboard::scopes::StepKind::{Angle, Bounded, Pan, ZoomLog2};
    if tree.get(PRESET).is_some() {
        return;
    }
    tree.register(Some(CHART), Scope::control(PRESET, "preset"));
    for (edit, label, components) in [
        (Q1_EDIT, "q₁ edit…", Q1_COMPONENTS),
        (Q2_EDIT, "q₂ edit…", Q2_COMPONENTS),
    ] {
        tree.register(Some(CHART), Scope::control(edit, label));
        for (id, name) in components.into_iter().zip(AXES) {
            tree.register(Some(edit), Scope::value(id, name, Bounded));
        }
    }
    tree.register(Some(CHART), Scope::control(BUILDER, "Chart builder…"));
    tree.register(Some(CHART), Scope::control(saved::SAVE, saved::SAVE_TEXT));
    tree.register(Some(CHART), Scope::control(DECODER, chart::DECODER_TEXT));
    tree.register(Some(NAVIGATE), Scope::value(CENTRE_U, "centre u", Pan));
    tree.register(Some(NAVIGATE), Scope::value(CENTRE_V, "centre v", Pan));
    tree.register(Some(NAVIGATE), Scope::value(ZOOM, "zoom", ZoomLog2));
    tree.register(Some(NAVIGATE), Scope::control(UNLOCK, "unlock"));
    tree.register(
        Some(NAVIGATE),
        Scope::control(OPEN_INSPECTOR, "open in Inspector"),
    );
    tree.register(
        Some(NAVIGATE),
        Scope::control(CENTRE_ON_PIN, lock::CENTRE_ON_PIN_TEXT),
    );
    tree.register(
        Some(NAVIGATE),
        Scope::control(CENTRE_ON_PIN_SETTING, lock::SETTING_TEXT),
    );
    tree.register(Some(NAVIGATE), Scope::control(RESET_NAVIGATE, reset::RESET));
    for (id, name) in SLIDERS.into_iter().zip(AXES) {
        tree.register(Some(SLICE_CENTRE), Scope::value(id, name, Bounded));
    }
    tree.register(
        Some(SLICE_CENTRE),
        Scope::control(RESET_SLICE_CENTRE, reset::RESET),
    );
    tree.register(Some(TILT), Scope::value(TAU1, "τ₁", Angle));
    tree.register(Some(TILT), Scope::menu(TILT_X, "tilt τ₁ into"));
    tree.register(Some(TILT), Scope::value(TAU2, "τ₂", Angle));
    tree.register(Some(TILT), Scope::menu(TILT_Y, "tilt τ₂ into"));
    tree.register(Some(TILT), Scope::value(GAMMA, "γ", Angle));
    tree.register(
        Some(TILT),
        Scope::control(TILT_MAP_SHEET, TiltMap::Sheet.name()),
    );
    tree.register(
        Some(TILT),
        Scope::control(TILT_MAP_LEAN, TiltMap::Lean.name()),
    );
    tree.register(Some(TILT), Scope::control(RESET_TILT, reset::RESET));
    for (key, action) in SHORTCUTS {
        tree.register_shortcut(key, action);
    }
}

/// Keeps the target dropdowns' entries those [`target_choices`] offers on `view`'s plane, in order, each named by its
/// axis (R-457 E5): re-registered only when the plane's axes change, so a menu the focus is in keeps its entries.
pub fn join_targets(tree: &mut ScopeTree, choices: &[usize]) {
    for (menu, entries) in [(TILT_X, TILT_X_ENTRIES), (TILT_Y, TILT_Y_ENTRIES)] {
        let want: Vec<ScopeId> = choices.iter().map(|&i| entries[i]).collect();
        if tree.children(Some(menu)) != want {
            tree.remove_children(menu);
            for &i in choices {
                tree.register(Some(menu), Scope::control(entries[i], AXES[i]));
            }
        }
    }
}

/// The rows the Manifold view, the figure and the compass add to the `?` overlay (render_gui_spec §G3's "In scope",
/// read with R-409: the arrows need Enter; the letter shortcuts act in either mode).
pub const SHORTCUTS: [(&str, &str); 11] = [
    (
        "Enter on a value",
        "interact: the arrows adjust it; Enter or Esc, back to navigating",
    ),
    (
        "Enter on a tilt target",
        "open it: ↑ ↓ choose, Enter picks, Esc closes it unchanged",
    ),
    ("Figure: arrows", "pan, after Enter"),
    ("Figure: + / −", "zoom, in either mode"),
    ("K", "lock under the pointer, or at the view's centre"),
    (
        "Compass: arrows",
        "after Enter: tilt in Tilt, move the slice along the normal in Slice; Shift ×10, Alt ×0.1",
    ),
    ("Compass: Tilt / Slice", "Enter on one sets the mode"),
    (
        "Compass: Cube / Plücker / Jacobi / Shape",
        "Enter on one switches the view",
    ),
    (
        "Compass: Plücker, after Enter",
        "arrows move the cell cursor, Shift to the end; Space steers to it",
    ),
    (
        "Compass: H / V / D",
        "Enter opens it: ↑ ↓ choose, Enter picks, Esc closes it unchanged",
    ),
    (
        "Compass: 4D: see Plücker",
        "Enter switches to the Plücker view",
    ),
];

// --- the chart in a preset's frame ------------------------------------------------------------------------------------

/// The length of `v`.
pub fn norm(v: &Latent) -> f64 {
    v.iter().map(|x| x * x).sum::<f64>().sqrt()
}

/// `a · b`.
pub fn dot(a: &Latent, b: &Latent) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// `a + k b`.
pub fn add(a: &Latent, k: f64, b: &Latent) -> Latent {
    std::array::from_fn(|i| a[i] + k * b[i])
}

/// The unit vector along axis `i`, `k` long.
pub fn axis(i: usize, k: f64) -> Latent {
    std::array::from_fn(|j| if j == i { k } else { 0.0 })
}

/// The slice axis of the preset `(a, b)`: [`SLICE_AXIS`], or the first axis neither shows. The slice frame's defaults
/// for a plane along `(a, b)`, and where the normal goes when the plane takes it (R-459 G4).
pub fn slice_axis(a: usize, b: usize) -> usize {
    if a != SLICE_AXIS && b != SLICE_AXIS {
        return SLICE_AXIS;
    }
    (0..LATENT_DIM)
        .find(|i| *i != a && *i != b)
        .expect("eight axes, two shown")
}

/// The axis `v` leans on most; the first of equals.
pub fn dominant(v: &Latent) -> usize {
    (0..LATENT_DIM).fold(
        0,
        |best, i| if v[i].abs() > v[best].abs() { i } else { best },
    )
}

/// The axis other than `off` that `v` leans on most; the first of equals, so the first axis not `off` where `v` holds
/// nothing else: a frame's two axes are two (R-459's "no dimension twice").
fn dominant_off(v: &Latent, off: usize) -> usize {
    (0..LATENT_DIM)
        .filter(|&i| i != off)
        .reduce(|best, i| if v[i].abs() > v[best].abs() { i } else { best })
        .expect("eight axes, one left out")
}

/// The axes `(a, b)` of a basis along two axes alone, `q₁` with no component but on `e_a` and `q₂` none but on `e_b`,
/// `a < b`, as a steer on the compass's Plücker grid sets it (R-452 C5); `None` for any other basis.
pub fn axis_pair(q1: &Latent, q2: &Latent) -> Option<(usize, usize)> {
    let only = |q: &Latent| {
        let mut on = (0..LATENT_DIM).filter(|&i| q[i] != 0.0);
        match (on.next(), on.next()) {
            (Some(i), None) => Some(i),
            _ => None,
        }
    };
    let (a, b) = (only(q1)?, only(q2)?);
    (a < b).then_some((a, b))
}

/// What of a basis may differ from its reading and still be that reading: the squared difference, as a share of the
/// basis's squared length, the floating point's noise as the preset cut's. Within this, a mirrored basis's axes the
/// other way round count as reading it back (R-459 G3); that is not the only case in which they are swapped.
const READS_BACK: f64 = 1e-18;

/// What `view`'s basis leaves of `q1`, `q2` on the components `counted`: the sum of the squared differences.
fn lost(view: &View, q1: &Latent, q2: &Latent, counted: &dyn Fn(usize) -> bool) -> f64 {
    let (p1, p2) = view.basis();
    (0..LATENT_DIM)
        .filter(|&k| counted(k))
        .map(|k| (p1[k] - q1[k]).powi(2) + (p2[k] - q2[k]).powi(2))
        .sum()
}

/// The axes of a basis tilted within `frame`'s targets on axes no preset names, as H and V can pick them: the two axes
/// the basis has anything on off the targets, `i < j`. How large a component is says nothing here: at `τ = ±90°` the
/// kept axis's is `cos 90° ≈ 6e-17`, and it is what still names the axis, [`View::basis`] leaving every other component
/// exactly 0. `None` where the basis has any other number of axes off the targets, or no plane on the two.
///
/// `misplaced` decides by the basis, whichever order `i < j` lands on (R-705). A positive determinant (`σ² cos τ₁ cos τ₂`
/// whatever `γ`) is `(i, j)` unless a target is misplaced: then `None`. A negative one is `(j, i)` where that order reads
/// the basis back: a view the map gives, a pair picked the other way round, kept to the ends of its range (R-459 G3), a
/// typed component's sign saying nothing of H and V. Any other mirrored basis is outside the map's image, and H and V are
/// its dominant axes (R-459 G3), `None`, but for one case: no target misplaced, and `(i, j)` keeps strictly more of the
/// tilt, the components on the targets, than `(j, i)`, so the tilt stays on its own target. A tie, no tilt to keep, is
/// `None`: a length typed on a picked pair does not swap H and V. With
/// `X = z_q3`, `Y = z_μ1`, `q₁ = ε e_α + 0.8 e_μ1`, `q₂ = e_β`, `ε = −0.6` reads back, `(z_β, z_α)`, and either side of it,
/// up to `|ε| = 0.8`, reads its dominant axes `(z_μ1, z_β)`. `read` is [`View::framed`]'s reading on an order.
fn tilted_axes(
    q1: &Latent,
    q2: &Latent,
    frame: &SliceFrame,
    misplaced: impl Fn(usize, usize) -> bool,
    read: impl Fn(usize, usize) -> View,
) -> Option<(usize, usize)> {
    let on_target =
        |i: usize| i64::from(frame.tilt_x) == i as i64 || i64::from(frame.tilt_y) == i as i64;
    let mut on = (0..LATENT_DIM).filter(|&i| !on_target(i) && (q1[i] != 0.0 || q2[i] != 0.0));
    let (i, j) = (on.next()?, on.next()?);
    if on.next().is_some() {
        return None;
    }
    let turn = q1[i] * q2[j] - q1[j] * q2[i];
    if turn > 0.0 {
        return (!misplaced(i, j)).then_some((i, j));
    }
    if turn == 0.0 {
        return None;
    }
    let swapped = read(j, i);
    if lost(&swapped, q1, q2, &|_| true) <= READS_BACK * (dot(q1, q1) + dot(q2, q2)) {
        return Some((j, i));
    }
    let keeps_more = lost(&read(i, j), q1, q2, &on_target) < lost(&swapped, q1, q2, &on_target);
    (keeps_more && !misplaced(i, j)).then_some((i, j))
}

/// The frame's three hidden dimensions `[d, X, Y]` on the axes `(a, b)`: each as the frame holds it, or as the slice axis
/// where it is one of `a`, `b` or no latent dimension, or with no frame ([`slice_axis`]).
fn hidden_on(frame: Option<&SliceFrame>, a: usize, b: usize) -> [usize; 3] {
    let axis = slice_axis(a, b);
    let on = |i: Option<u32>| {
        i.and_then(|i| usize::try_from(i).ok())
            .filter(|&i| i < LATENT_DIM && i != a && i != b)
            .unwrap_or(axis)
    };
    [
        on(frame.map(|f| f.normal)),
        on(frame.map(|f| f.tilt_x)),
        on(frame.map(|f| f.tilt_y)),
    ]
}

/// What of a basis may differ from the one a view's angles give and the angles still stand, as [`READS_BACK`] measures
/// it: an angle off by about 10⁻¹² rad, the resets' home tolerance, so an angle the resets tell from 0 is never hidden
/// by stored angles that no longer give the basis; rounding, a few ulps, is far below it.
pub const STANDS: f64 = 1e-24;

/// How far, in degrees, a reading's angle may be from the stored one and still be it: the rounding of reading an angle
/// off a basis, `atan2` of components each within a few ulps, about 10⁻¹⁴°, with room.
pub const ANGLE_READS_BACK: f64 = 1e-9;

/// `radians` in degrees as stored: the value to 10⁻⁹° where that value turns back into exactly `radians`, so an angle set
/// as 150° and held in radians writes back 150°, not `150.00000000000003`; else `radians.to_degrees()`.
pub fn degrees(radians: f64) -> f64 {
    let raw = radians.to_degrees();
    let round = (raw * 1e9).round() / 1e9;
    if round.to_radians() == radians {
        round + 0.0
    } else {
        raw
    }
}

/// The rotation `γ` of `q1`, `q2` as the axes `(a, b)` read it, and the two turned back by it: `(γ, σ u₁, σ u₂)` for a
/// basis [`View::basis`] gives, whose `σ u₁` is on `e_a` and `e_X` alone and `σ u₂` on `e_b` and `e_Y` alone.
fn turned_back(a: usize, b: usize, q1: &Latent, q2: &Latent) -> (f64, Latent, Latent) {
    let gamma = if exact::hypot(q1[a], q2[a]) >= exact::hypot(q1[b], q2[b]) {
        exact::atan2(-q2[a], q1[a])
    } else {
        exact::atan2(q1[b], q2[b])
    };
    let (sin_g, cos_g) = exact::sin_cos(gamma);
    let u1 = add(&q1.map(|v| v * cos_g), -sin_g, q2);
    let u2 = add(&q2.map(|v| v * cos_g), sin_g, q1);
    (gamma, u1, u2)
}

/// The chart, as the panel reads it in a preset's frame and the slice frame's hidden dimensions.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// The preset whose frame holds the basis, by its index in [`PRESETS`]; `None` for a basis edited out of every
    /// preset's frame, read in the frame of its dominant axes.
    pub preset: Option<usize>,
    /// The axis `q₁` is named by.
    pub a: usize,
    /// The axis `q₂` is named by.
    pub b: usize,
    /// The slice normal, the dimension the slice moves through: the compass cube's depth axis.
    pub d: usize,
    /// The target `τ₁` tilts `q₁` into, `e_X` (R-457).
    pub x: usize,
    /// The target `τ₂` tilts `q₂` into, `e_Y`.
    pub y: usize,
    /// The scale `σ`.
    pub scale: f64,
    /// The tilt `τ₁`, in radians.
    pub tau1: f64,
    /// The tilt `τ₂`, in radians.
    pub tau2: f64,
    /// The rotation `γ`, in radians.
    pub gamma: f64,
    /// The tilt map with one target and both angles set: Tip as sheet, the default, or Lean each axis.
    pub map: TiltMap,
}

impl View {
    /// The view of `plane`'s basis with the slice frame's defaults, each hidden dimension the slice axis of the axes
    /// it is read on ([`slice_axis`]): the frame a plane had before R-457, and has until a target is picked.
    pub fn of(plane: &Plane) -> Self {
        Self::framed(plane, None)
    }

    /// The view of `sim`'s chart: its basis read with its slice frame (gui_state_contract §2).
    pub fn read(sim: &SimConfig) -> Self {
        Self::framed(&sim.plane, Some(&sim.slice.frame))
    }

    /// The view of `plane`'s basis with the slice frame `frame`, or its defaults: the first preset whose frame holds
    /// it, or its dominant axes' frame. A basis along two axes alone, `q₁` along `e_a` and `q₂` along `e_b`, `a < b`,
    /// reads as that pair untilted, the plane a steer on the compass's Plücker grid sets (R-452 C5); a preset's pair
    /// reads as before. On the axes `(a, b)` each of the frame's three is read as the frame holds it, or as the slice
    /// axis where it is one of `a`, `b`, which no frame holds for its own plane (R-459 G4), or no latent dimension; a
    /// preset is found only where the frame holds none of its axes.
    ///
    /// The exact readings come first. [`View::basis`] leaves every component off its axes and targets exactly 0, and a
    /// kept axis at `τ = ±90°` is itself only `cos 90° ≈ 6e-17`, so a basis on two axes and its targets exactly is read
    /// on them, however small a component, before any preset is allowed its rounding: otherwise a pair picked with H or
    /// V loses that axis at the tilt's ends (R-459 G3). Only a basis no exact reading holds is a preset's with stray
    /// components at the floating point's noise, and failing that its dominant axes' frame.
    ///
    /// With `X ≠ Y` a reading on axes also needs each target on its own vector: `Y` on `q₁` or `X` on `q₂` is no tilt of
    /// the plane, past the floating point's noise, unless that reading gives the basis back, as a turned view's does,
    /// having both as typed (R-705). Such a basis reads in its dominant axes' frame, whatever the sign of its determinant and
    /// whichever way round its axes lie. A mirrored basis whose swapped order reads it back is no such basis: it is in the
    /// map's image, and `tilted_axes` keeps it there.
    ///
    /// With a frame, the map is the frame's and its stored angles are read as [`View::stood`] reads them: as set, where
    /// they give the basis. With none there is no stored map or angles, and the view is the reading's own, Lean each
    /// axis, whose image the reading reads ([`View::of`]).
    pub fn framed(plane: &Plane, frame: Option<&SliceFrame>) -> Self {
        let read = Self::reading(plane, frame);
        match frame {
            None => read,
            Some(f) => Self::stood(plane, f, read),
        }
    }

    /// The reading of `plane`'s basis on `frame`'s axes and targets as Lean each axis reads it, each angle in
    /// `[−90°, 90°]`: what [`View::framed`] read before the tilt map, its map Lean each axis.
    fn reading(plane: &Plane, frame: Option<&SliceFrame>) -> Self {
        let (q1, q2) = (&plane.q1, &plane.q2);
        let total = dot(q1, q1) + dot(q2, q2);
        let hidden = |a: usize, b: usize| hidden_on(frame, a, b);
        let holds = |a: usize, b: usize| -> bool {
            let [_, x, y] = hidden(a, b);
            (0..LATENT_DIM)
                .filter(|i| ![a, b, x, y].contains(i))
                .all(|i| q1[i] == 0.0 && q2[i] == 0.0)
        };
        // `Y` on `q₁` or `X` on `q₂`, past the noise, that the reading on `(a, b)` does not give back. With one target there
        // is no wrong vector: both tilt into it.
        let misplaced = |a: usize, b: usize| -> bool {
            let [d, x, y] = hidden(a, b);
            let typed = q1[y] * q1[y] + q2[x] * q2[x];
            let reading = Self::in_frame(None, a, b, [d, x, y], q1, q2);
            x != y && typed.min(lost(&reading, q1, q2, &|_| true)) > READS_BACK * total
        };
        if let Some((a, b)) = axis_pair(q1, q2) {
            let preset = PRESETS.iter().position(|&p| p == (a, b));
            return Self::in_frame(preset, a, b, hidden(a, b), q1, q2);
        }
        // A frame holding one of a preset's axes is not that preset's (R-459 G4), so a plane tilted within a 3-space
        // two presets share is read in the preset the frame fits: `z_q3 × z_μ1` into `z_α` is not `z_α × z_μ1` into
        // `z_q3` while the normal is `z_α`.
        let fits = |a: usize, b: usize| {
            frame.is_none_or(|f| {
                [f.normal, f.tilt_x, f.tilt_y]
                    .into_iter()
                    .all(|i| usize::try_from(i).is_ok_and(|i| i != a && i != b))
            })
        };
        // A preset's pair the other way round, `q₁` on its `e_b` and `q₂` on its `e_a`, is no turn of the preset, whose
        // determinant on its axes is `σ² cos τ₁ cos τ₂ ≥ 0`: it is the axes H and V picked so (R-459 G3).
        let turn = |a: usize, b: usize| q1[a] * q2[b] - q1[b] * q2[a];
        let exactly = |a: usize, b: usize| turn(a, b) >= 0.0 && holds(a, b) && !misplaced(a, b);
        let within_noise = |a: usize, b: usize| {
            let off: f64 = {
                let [_, x, y] = hidden(a, b);
                (0..LATENT_DIM)
                    .filter(|i| ![a, b, x, y].contains(i))
                    .map(|i| q1[i] * q1[i] + q2[i] * q2[i])
                    .sum()
            };
            turn(a, b) >= -1e-12 * total
                && off <= 1e-18 * total.max(f64::MIN_POSITIVE)
                && !misplaced(a, b)
        };
        let preset_where = |test: &dyn Fn(usize, usize) -> bool| {
            PRESETS.iter().position(|&(a, b)| fits(a, b) && test(a, b))
        };
        let (found, (a, b)) = if let Some(p) = preset_where(&exactly) {
            (Some(p), PRESETS[p])
        } else if let Some(pair) = frame.and_then(|f| {
            tilted_axes(q1, q2, f, misplaced, |a, b| {
                Self::in_frame(None, a, b, hidden(a, b), q1, q2)
            })
        }) {
            (None, pair)
        } else if let Some(p) = preset_where(&within_noise) {
            (Some(p), PRESETS[p])
        } else {
            let a = dominant(q1);
            // `q₂` wholly on `a` leaves `q₁` to name the plane; with nothing there either, there is no plane to name.
            let other = if (0..LATENT_DIM).any(|i| i != a && q2[i] != 0.0) {
                q2
            } else {
                q1
            };
            (None, (a, dominant_off(other, a)))
        };
        Self::in_frame(found, a, b, hidden(a, b), q1, q2)
    }

    /// The scale, tilts and rotation of `q1`, `q2` on the axes `(a, b)`, the normal `d` and the targets `x`, `y`. `σ` is
    /// read whole (R-705): the `e_a` column's length `|(q₁[a], q₂[a])|`, `σ u₁`'s part on `e_X`, and what `σ u₁` holds off
    /// `e_a`, `e_b` and `e_X`, which [`View::basis`] leaves 0. A basis sheared on its own axes reads as it did: `σ u₁`'s
    /// parts on `e_a` and `e_b` do not enter, the column standing for the first.
    fn in_frame(
        preset: Option<usize>,
        a: usize,
        b: usize,
        [d, x, y]: [usize; 3],
        q1: &Latent,
        q2: &Latent,
    ) -> Self {
        let cos1 = exact::hypot(q1[a], q2[a]);
        let cos2 = exact::hypot(q1[b], q2[b]);
        let (gamma, u1, u2) = turned_back(a, b, q1, q2);
        let (sin1, sin2) = (u1[x], u2[y]);
        let stray = (0..LATENT_DIM)
            .filter(|i| ![a, b, x].contains(i))
            .map(|i| u1[i] * u1[i])
            .sum::<f64>()
            .sqrt();
        // `+ 0.0` reads a −0 angle as 0, as the readouts show it.
        Self {
            preset,
            a,
            b,
            d,
            x,
            y,
            scale: exact::hypot(exact::hypot(cos1, sin1), stray),
            tau1: exact::atan2(sin1, cos1) + 0.0,
            tau2: exact::atan2(sin2, cos2) + 0.0,
            gamma: gamma + 0.0,
            map: TiltMap::Lean,
        }
    }

    /// The basis `(q₁, q₂)` of this view: `u₁ = cos τ₁ e_a + sin τ₁ e_X`, `u₂ = cos τ₂ e_b + sin τ₂ e_Y`, turned by `γ`
    /// and scaled by `σ` (R-457 E1).
    ///
    /// Under Tip as sheet with one target and both angles set it is the kernel's rotation by `m = √(τ₁² + τ₂²)` about
    /// `(τ₂ e_a − τ₁ e_b)/m`, wrapped in total tip past 180° ([`SliceFrame::latent_basis`]): the one
    /// case where the maps differ (R2). Every other view takes Lean each axis's arithmetic, bit for bit as before.
    pub fn basis(&self) -> (Latent, Latent) {
        if self.sheet() {
            let index = |i: usize| u32::try_from(i).unwrap_or(u32::MAX);
            if let Some(basis) =
                self.frame()
                    .latent_basis(index(self.a), index(self.b), self.scale, self.gamma)
            {
                return basis;
            }
        }
        let (s1, c1) = exact::sin_cos(self.tau1);
        let (s2, c2) = exact::sin_cos(self.tau2);
        let (sg, cg) = exact::sin_cos(self.gamma);
        let u1 = add(&axis(self.a, c1), s1, &axis(self.x, 1.0));
        let u2 = add(&axis(self.b, c2), s2, &axis(self.y, 1.0));
        let q1 = add(&u1.map(|x| x * cg * self.scale), sg * self.scale, &u2);
        let q2 = add(&u2.map(|x| x * cg * self.scale), -sg * self.scale, &u1);
        (q1, q2)
    }

    /// Whether the maps differ on this view and it takes Tip as sheet's rotation: the map Tip as sheet, one target, both
    /// angles set.
    pub fn sheet(&self) -> bool {
        self.map == TiltMap::Sheet && self.x == self.y && self.tau1 != 0.0 && self.tau2 != 0.0
    }

    /// The slice frame this view is read with: its normal, targets and map, and its angles in degrees ([`degrees`]).
    pub fn frame(&self) -> SliceFrame {
        let index = |i: usize| u32::try_from(i).expect("a latent index");
        SliceFrame {
            normal: index(self.d),
            tilt_x: index(self.x),
            tilt_y: index(self.y),
            tilt_map: self.map,
            tau1: degrees(self.tau1),
            tau2: degrees(self.tau2),
        }
    }

    /// Whether this view gives `plane`'s basis, to rounding: the squared difference within [`STANDS`] of the basis's
    /// squared length.
    pub fn gives(&self, plane: &Plane) -> bool {
        let total = dot(&plane.q1, &plane.q1) + dot(&plane.q2, &plane.q2);
        lost(self, &plane.q1, &plane.q2, &|_| true) <= STANDS * total
    }

    /// `read`, the reading of `plane`'s basis on `frame`, with the frame's map, and the frame's stored angles where they
    /// stand (the rule in `SliceFrame`'s note): `read` itself where it gives the basis at the stored angles, to
    /// rounding, so a view the reading holds keeps its bits; else the view at the stored angles, as set, on the axes
    /// that give the basis, at its own scale and rotation ([`View::at_angles`]). Where they do not stand, the basis's own
    /// angles: the reading where it gives the basis and the maps agree on it, else, under Tip as sheet with one target,
    /// the angles its normal reads ([`View::sheet_read`]), else the reading, a basis no angles give.
    fn stood(plane: &Plane, frame: &SliceFrame, read: Self) -> Self {
        let read = Self {
            map: frame.tilt_map,
            ..read
        };
        let stored = (frame.tau1, frame.tau2);
        let near = |rad: f64, deg: f64| (rad.to_degrees() - deg).abs() <= ANGLE_READS_BACK;
        let holds = read.gives(plane);
        if holds && near(read.tau1, stored.0) && near(read.tau2, stored.1) {
            return read;
        }
        if stored.0.is_finite() && stored.1.is_finite() {
            if let Some(view) = Self::at_angles(plane, frame, &read, stored) {
                return view;
            }
        }
        // Where the maps differ on the reading, several angles give one basis under Tip as sheet; its own read-back,
        // the normal's, keeps the reading's `γ` where it can, so it comes first.
        if holds && !read.sheet() {
            return read;
        }
        Self::sheet_read(plane, frame, &read).unwrap_or(read)
    }

    /// The axes `(a, b)` a view of `plane` on `frame` may lie on: the reading's, then the two the basis has anything on
    /// off the targets, either way round (past 90° of tip the determinant on them is negative).
    fn candidates(plane: &Plane, frame: &SliceFrame, read: &Self) -> Vec<(usize, usize)> {
        let target =
            |i: usize| i64::from(frame.tilt_x) == i as i64 || i64::from(frame.tilt_y) == i as i64;
        let on: Vec<usize> = (0..LATENT_DIM)
            .filter(|&i| !target(i) && (plane.q1[i] != 0.0 || plane.q2[i] != 0.0))
            .collect();
        let mut out = vec![(read.a, read.b)];
        if let [i, j] = on[..] {
            for pair in [(i, j), (j, i)] {
                if !out.contains(&pair) {
                    out.push(pair);
                }
            }
        }
        out
    }

    /// The view of `plane` on `frame` at the angles `(τ₁, τ₂)` in degrees, on the first of the [`View::candidates`] axes
    /// where it gives the basis: its scale `σ` and rotation `γ` the least-squares fit of `q₁ = σ(cos γ û₁ + sin γ û₂)`,
    /// `q₂ = σ(cos γ û₂ − sin γ û₁)` to the map's untilted columns `û₁`, `û₂` at those angles. `None` where none gives it.
    fn at_angles(
        plane: &Plane,
        frame: &SliceFrame,
        read: &Self,
        (t1, t2): (f64, f64),
    ) -> Option<Self> {
        Self::candidates(plane, frame, read)
            .into_iter()
            .find_map(|(a, b)| {
                let [d, x, y] = hidden_on(Some(frame), a, b);
                let preset = if (a, b) == (read.a, read.b) {
                    read.preset
                } else {
                    PRESETS.iter().position(|&p| p == (a, b)).filter(|_| {
                        [frame.normal, frame.tilt_x, frame.tilt_y]
                            .into_iter()
                            .all(|i| usize::try_from(i).is_ok_and(|i| i != a && i != b))
                    })
                };
                let unit = Self {
                    preset,
                    a,
                    b,
                    d,
                    x,
                    y,
                    scale: 1.0,
                    tau1: t1.to_radians(),
                    tau2: t2.to_radians(),
                    gamma: 0.0,
                    map: frame.tilt_map,
                };
                let (u1, u2) = unit.basis();
                let (q1, q2) = (&plane.q1, &plane.q2);
                let norms = dot(&u1, &u1) + dot(&u2, &u2);
                let c = (dot(q1, &u1) + dot(q2, &u2)) / norms;
                let s = (dot(q1, &u2) - dot(q2, &u1)) / norms;
                let view = Self {
                    scale: exact::hypot(c, s),
                    gamma: exact::atan2(s, c) + 0.0,
                    ..unit
                };
                view.gives(plane).then_some(view)
            })
    }

    /// Tip as sheet's read-back with one target: on each of the [`View::candidates`] axes whose 3-space `(e_a, e_b, e_X)`
    /// holds the basis, its normal `n = q₁ × q₂` is `R e_X = (−τ₁ sin m/m, −τ₂ sin m/m, cos m)`, so the total tip is
    /// `m = atan2(|(n_a, n_b)|, n_X)` in `[0°, 180°]` and `(τ₁, τ₂) = −m (n_a, n_b)/|(n_a, n_b)|`; the view at those angles
    /// where it gives the basis ([`View::at_angles`]); of those the one with the least `|γ|`, the first on a tie: past 90°
    /// of tip the axes either way round give the basis, the swapped ones at `180° − m` and `γ` turned by 180°, and the
    /// reading, which picks its axes by the determinant's sign, would read the swapped. `None` under Lean each axis,
    /// with two targets, at `m = 0` or 180° (no direction), or where no axes give it.
    fn sheet_read(plane: &Plane, frame: &SliceFrame, read: &Self) -> Option<Self> {
        if frame.tilt_map != TiltMap::Sheet || frame.tilt_x != frame.tilt_y {
            return None;
        }
        let (q1, q2) = (&plane.q1, &plane.q2);
        let fits = Self::candidates(plane, frame, read)
            .into_iter()
            .filter_map(|(a, b)| {
                let [_, x, _] = hidden_on(Some(frame), a, b);
                if (0..LATENT_DIM)
                    .any(|i| ![a, b, x].contains(&i) && (q1[i] != 0.0 || q2[i] != 0.0))
                {
                    return None;
                }
                let n = [
                    q1[b] * q2[x] - q1[x] * q2[b],
                    q1[x] * q2[a] - q1[a] * q2[x],
                    q1[a] * q2[b] - q1[b] * q2[a],
                ];
                let side = exact::hypot(n[0], n[1]);
                if side == 0.0 {
                    return None;
                }
                let m = exact::atan2(side, n[2]).to_degrees();
                let angles = (-m * n[0] / side, -m * n[1] / side);
                let only = Self { a, b, ..*read };
                Self::at_angles(plane, frame, &only, angles).filter(|v| (v.a, v.b) == (a, b))
            });
        fits.fold(None, |best: Option<Self>, v| match best {
            Some(b) if b.gamma.abs() <= v.gamma.abs() => Some(b),
            _ => Some(v),
        })
    }

    /// The zoom, in log₂: `−log₂ σ`. Absolute, as the depth readout counts it; the zoom row reads [`View::zoom_row`].
    pub fn zoom(&self) -> f64 {
        -exact::log2(self.scale)
    }

    /// The window `σ_h` the zoom row reads against: the active preset's, or 1 with none (§G2, REQ-GUI-224).
    pub fn window(&self) -> f64 {
        self.preset.map_or(1.0, |p| PRESET_HOMES[p].window)
    }

    /// The zoom as its row reads it: `log₂(σ_h / σ)`, 0 at the preset's window (R-466, REQ-GUI-224).
    pub fn zoom_row(&self) -> f64 {
        self.zoom_row_of(self.window())
    }

    /// [`View::zoom_row`] read against the window `window`: a saved chart's.
    pub fn zoom_row_of(&self, window: f64) -> f64 {
        exact::log2(window) + self.zoom()
    }

    /// [`ZOOM_RANGE`] as the zoom row reads it. A preset's choice keeps `σ` (§G2), so the row moves with the window; the
    /// span moves too, or the slider would pin its handle at an end for a `σ` inside `ZOOM_RANGE` and reach one past it.
    pub fn zoom_row_range(&self) -> std::ops::RangeInclusive<f64> {
        self.zoom_row_range_of(self.window())
    }

    /// [`View::zoom_row_range`] read against the window `window`.
    pub fn zoom_row_range_of(&self, window: f64) -> std::ops::RangeInclusive<f64> {
        let window = exact::log2(window);
        ZOOM_RANGE.0 + window..=ZOOM_RANGE.1 + window
    }

    /// This view at the zoom row's reading `row`.
    pub fn with_zoom_row(self, row: f64) -> Self {
        self.with_zoom_row_of(row, self.window())
    }

    /// [`View::with_zoom_row`] read against the window `window`.
    pub fn with_zoom_row_of(self, row: f64, window: f64) -> Self {
        self.with_zoom(row - exact::log2(window))
    }

    /// This view at zoom `zoom`.
    pub fn with_zoom(self, zoom: f64) -> Self {
        Self {
            scale: exact::exp2(-zoom),
            ..self
        }
    }

    /// The preset's name, by its axes (§G2), or the dominant axes' for an edited basis.
    pub fn name(&self) -> String {
        format!("{} × {}", AXES[self.a], AXES[self.b])
    }
}

/// The guards' cut on [`plane_s`] (R-451 B11, REQ-GUI-203): below it [`in_plane`] and [`chart_coords`] read the basis
/// as spanning no plane. Numerical, not an R-71 calibration: the computed `s²` is off by up to about `17ε`, so a basis
/// with no plane can read `s` up to `√(17ε) ≈ 6.1·10⁻⁸`, and 10⁻⁶ is the first power of ten at least ten times that
/// floor. It is not the compass's 10⁻³ drawing cut: `s` is small also where the vectors' norms differ (`s ≈ 2r` for
/// orthogonal vectors of norm ratio `r`), and a plane and its pivot exist there.
pub const PLANE_S_CUT: f64 = 1e-6;

/// R-451 B11's scale-free test of the basis `(q₁, q₂)`: `s = 2√(g₁₁g₂₂ − g₁₂²) / (g₁₁ + g₂₂)`, `g` their Gram matrix,
/// `2|q₁ × q₂| / (|q₁|² + |q₂|²)` in the cube's frame. It is 0 only where `q₁`, `q₂` span no plane, is unchanged by
/// scaling both together, and `s ≤ sin θ`, `θ` the angle between them. A negative `g₁₁g₂₂ − g₁₂²`, rounding, reads as 0,
/// and so does the zero basis.
pub fn plane_s(q1: &Latent, q2: &Latent) -> f64 {
    let (g11, g12, g22) = (dot(q1, q1), dot(q1, q2), dot(q2, q2));
    let total = g11 + g22;
    if total == 0.0 {
        return 0.0;
    }
    2.0 * (g11 * g22 - g12 * g12).max(0.0).sqrt() / total
}

/// Whether the guards read `plane`'s basis as spanning no plane by [`plane_s`]: `s < `[`PLANE_S_CUT`]. Each guard keeps
/// its own sine test beside it.
pub(crate) fn spans_no_plane(plane: &Plane) -> bool {
    plane_s(&plane.q1, &plane.q2) < PLANE_S_CUT
}

/// How far apart two planes may be and still be one: the squared distance of each unit basis vector from the other
/// plane, the floating point's noise with room (the comparison is of planes, not of a calibrated quantity).
pub const SAME_PLANE: f64 = 1e-20;

/// Whether the bases `p` and `q` span the same plane, compared up to sign: each unit vector of one lies in
/// the span of the other, so a mirrored basis or a turned one is the same plane. `false` where either spans no plane.
/// A readout's comparison: nothing it compares is written back.
pub fn same_plane(p: (&Latent, &Latent), q: (&Latent, &Latent)) -> bool {
    let within = |v: &Latent, (a, b): (&Latent, &Latent)| -> Option<f64> {
        let plane = Plane {
            z0: [0.0; LATENT_DIM],
            q1: *a,
            q2: *b,
        };
        let n = norm(v);
        let unit = v.map(|x| x / n);
        let (s, t) = chart_coords(&plane, &unit)?;
        let back = point(&plane, s, t);
        Some(back.iter().zip(&unit).map(|(x, y)| (x - y).powi(2)).sum())
    };
    [(p.0, q), (p.1, q), (q.0, p), (q.1, p)]
        .into_iter()
        .all(|(v, plane)| norm(v) > 0.0 && within(v, plane).is_some_and(|d| d <= SAME_PLANE))
}

/// The in-plane coordinates of `z` along `q̂₁` and `q̂₂`, the unit basis directions: the `(u, v)` with `z`'s projection
/// on the plane's span `u q̂₁ + v q̂₂`. `None` for a degenerate basis: where the sine test `1 − (q̂₁·q̂₂)² ≤ 10⁻¹²` fires
/// or `s < `[`PLANE_S_CUT`] (R-451 B11, REQ-GUI-203).
pub fn in_plane(plane: &Plane, z: &Latent) -> Option<(f64, f64)> {
    // A zero basis vector reads `s = 0`, so the cut also keeps the divisions below off a zero norm.
    if spans_no_plane(plane) {
        return None;
    }
    let (n1, n2) = (norm(&plane.q1), norm(&plane.q2));
    let (h1, h2) = (plane.q1.map(|x| x / n1), plane.q2.map(|x| x / n2));
    let g = dot(&h1, &h2);
    let det = 1.0 - g * g;
    if det <= 1e-12 {
        return None;
    }
    let (c1, c2) = (dot(z, &h1), dot(z, &h2));
    Some(((c1 - g * c2) / det, (c2 - g * c1) / det))
}

/// The chart point `z(s, t) = z₀ + (2s−1) q₁ + (2t−1) q₂`, `t` Y-up (chart_decoder_contract Part 3).
pub fn point(plane: &Plane, s: f64, t: f64) -> Latent {
    add(
        &add(&plane.z0, 2.0 * s - 1.0, &plane.q1),
        2.0 * t - 1.0,
        &plane.q2,
    )
}

/// Where `z` falls in the chart, `(s, t)`: the inverse of [`point`] on the plane through `z₀`, `z`'s out-of-plane part
/// dropped. `None` for a degenerate basis: where the sine test `g₁₁g₂₂ − g₁₂² ≤ 10⁻²⁴ g₁₁g₂₂` fires or
/// `s < `[`PLANE_S_CUT`] (R-451 B11, REQ-GUI-203).
pub fn chart_coords(plane: &Plane, z: &Latent) -> Option<(f64, f64)> {
    let r = add(z, -1.0, &plane.z0);
    let (g11, g12, g22) = (
        dot(&plane.q1, &plane.q1),
        dot(&plane.q1, &plane.q2),
        dot(&plane.q2, &plane.q2),
    );
    let det = g11 * g22 - g12 * g12;
    if det <= 1e-24 * (g11 * g22).max(f64::MIN_POSITIVE) || spans_no_plane(plane) {
        return None;
    }
    let (c1, c2) = (dot(&r, &plane.q1), dot(&r, &plane.q2));
    let (x, y) = ((g22 * c1 - g12 * c2) / det, (g11 * c2 - g12 * c1) / det);
    Some(((x + 1.0) / 2.0, (y + 1.0) / 2.0))
}

// --- the edits --------------------------------------------------------------------------------------------------------

/// A `SetField` on `z₀`.
pub fn z0_edit(z0: Latent) -> SetField {
    sim(SimField::Z0(z0))
}

/// A `SetField` on the basis.
pub fn basis_edit((q1, q2): (Latent, Latent)) -> SetField {
    sim(SimField::Basis { q1, q2 })
}

/// A `SetField` on the slice frame, with the basis where the same pick changes it: one history entry (R-457 E3).
pub fn frame_edit(frame: SliceFrame, basis: Option<(Latent, Latent)>) -> SetField {
    sim(SimField::SliceFrame { frame, basis })
}

/// The dimensions a target dropdown offers on the plane `(a, b)`: the six not `e_a` or `e_b`, the slice normal among
/// them, in [`AXES`]'s order (R-457 E5).
pub fn target_choices(a: usize, b: usize) -> Vec<usize> {
    (0..LATENT_DIM).filter(|&i| i != a && i != b).collect()
}

/// Which tilt angle's target: `τ₁`'s, `X`, or `τ₂`'s, `Y`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// "tilt τ₁ into \[X\]".
    X,
    /// "tilt τ₂ into \[Y\]".
    Y,
}

/// The pick of `to` as `which`'s target on `view` (R-457): one `SetField` on the slice frame, carrying the basis
/// re-tilted into `e_to` where that target's angle is not 0, and the slice frame alone where it is. `None` for the
/// target it already is, or a dimension the dropdown does not offer.
pub fn target_edit(view: &View, which: Target, to: usize) -> Option<SetField> {
    if !target_choices(view.a, view.b).contains(&to) {
        return None;
    }
    let (now, angle, picked) = match which {
        Target::X => (view.x, view.tau1, View { x: to, ..*view }),
        Target::Y => (view.y, view.tau2, View { y: to, ..*view }),
    };
    if to == now {
        return None;
    }
    let basis = (angle != 0.0).then(|| picked.basis());
    Some(frame_edit(picked.frame(), basis))
}

/// The pick of `to` as the slice normal on `view` (R-459 G3): one `SetField` on the slice frame, a target equal to the old
/// normal following it (R-457 E4), carrying the basis re-tilted where a target that followed has a non-zero angle. `None`
/// for the normal it already is, or a dimension in the plane.
pub fn normal_edit(view: &View, to: usize) -> Option<SetField> {
    if to == view.d || !target_choices(view.a, view.b).contains(&to) {
        return None;
    }
    let follow = |t: usize| if t == view.d { to } else { t };
    let picked = View {
        d: to,
        x: follow(view.x),
        y: follow(view.y),
        ..*view
    };
    let retilts =
        (picked.x != view.x && view.tau1 != 0.0) || (picked.y != view.y && view.tau2 != 0.0);
    Some(frame_edit(picked.frame(), retilts.then(|| picked.basis())))
}

/// The slice frame `frame` once the plane's axes are `(a, b)` (R-459 G4, R-457 E4): a normal the plane takes moves by
/// the slice-axis rule ([`slice_axis`]); a target equal to the old normal follows it, and one the plane takes resets to
/// the normal, moved first; the rest keep their own.
pub fn frame_on(frame: SliceFrame, a: usize, b: usize) -> SliceFrame {
    let taken = |i: u32| usize::try_from(i).map_or(true, |i| i >= LATENT_DIM || i == a || i == b);
    let normal = if taken(frame.normal) {
        u32::try_from(slice_axis(a, b)).expect("a latent index")
    } else {
        frame.normal
    };
    let target = |t: u32| {
        if t == frame.normal || taken(t) {
            normal
        } else {
            t
        }
    };
    SliceFrame {
        normal,
        tilt_x: target(frame.tilt_x),
        tilt_y: target(frame.tilt_y),
        ..frame
    }
}

/// The edit moving `sim`'s basis to `basis`, a preset or Chart's basis editor: a `SetField` on the basis where the
/// slice frame still fits the new plane, else one on the slice frame [`frame_on`] the new plane's axes, carrying the
/// basis, so the normal leaves the plane in the same history entry (R-459 G4, REQ-GUI-205).
pub fn plane_edit(sim: &SimConfig, basis: (Latent, Latent)) -> SetField {
    let plane = Plane {
        z0: sim.plane.z0,
        q1: basis.0,
        q2: basis.1,
    };
    let view = View::framed(&plane, Some(&sim.slice.frame));
    let frame = frame_on(sim.slice.frame, view.a, view.b);
    if frame == sim.slice.frame {
        basis_edit(basis)
    } else {
        frame_edit(frame, Some(basis))
    }
}

/// The edits `edits`, made against `sim`, with each basis edit turned about the pin while locked (render_gui_spec §G4:
/// tilt, rotation, zoom and chart changes "all turn about the pin"): the engine's rebase ([`dispatch::rebase`]) puts the
/// `SetField` on `z₀` that keeps the pin's pixel where it is ahead of the basis edit. Free, or with the anchor at the
/// centre, or with a degenerate basis, the edits pass as they are. The edits are read in order, each against the state
/// the earlier ones leave. [`commands_about_the_pin`] flattened.
pub fn about_the_pin(
    edits: Vec<SetField>,
    sim: &engine::contract::sim_config::SimConfig,
) -> Vec<SetField> {
    commands_about_the_pin(edits, sim)
        .into_iter()
        .flatten()
        .collect()
}

/// [`about_the_pin`]'s edits as commands, one per edit of `edits`: the edit, preceded by its recentring `SetField` on
/// `z₀` where it has one, so the app sends the two under one history key, one entry (gui_state_contract §2, "A command
/// of several edits is one history entry"; R-458).
pub fn commands_about_the_pin(
    edits: Vec<SetField>,
    sim: &engine::contract::sim_config::SimConfig,
) -> Vec<Vec<SetField>> {
    let mut state = sim.clone();
    let mut out = Vec::with_capacity(edits.len());
    for edit in edits {
        let command = turned(edit, &state.plane, &state.lock);
        for e in &command {
            written(&mut state, e);
        }
        out.push(command);
    }
    out
}

/// One edit's command, made against `plane` and `lock` as they stand: a basis edit, locked with the anchor off the
/// centre, preceded by its recentring `SetField` on `z₀`; any other edit as it is.
fn turned(edit: SetField, plane: &Plane, lock: &Lock) -> Vec<SetField> {
    let pivot = lock
        .locked
        .then(|| chart_coords(plane, &lock.z_locked))
        .flatten();
    turned_about(edit, plane, pivot)
}

/// One edit's command on `plane`, turned about the chart point `pivot`: the engine's rebase ([`dispatch::rebase`]).
pub fn turned_about(edit: SetField, plane: &Plane, pivot: Option<(f64, f64)>) -> Vec<SetField> {
    dispatch::rebase(plane, pivot, edit)
}

/// A `SetField` on the lock.
pub fn lock_edit(lock: Lock) -> SetField {
    sim(SimField::Lock(lock))
}

fn sim(field: SimField) -> SetField {
    SetField {
        edit: Edit::Sim(field),
        no_history: false,
    }
}

/// The compass's mode (render_gui_spec §G2, R-409): set by its Tilt and Slice buttons, and by the slider touched last.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Touch {
    /// Tilt, the default: the Tilt button, or a tilt touched last: `τ₁`, `τ₂`, `γ`, or a tilt on the compass.
    #[default]
    Tilt,
    /// Slice: the Slice button, or a slice slider touched last: a Slice centre slider, or a slice on the compass.
    Slice,
}

/// The GUI's own scratch state for the panel and the compass: never the engine's, never undoable (R-69).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scratch {
    /// The figure point the last lock was made at, for a time-axis chart to read `(IC, t)` from.
    pub lock_at: Option<[f64; 2]>,
    /// The lock badge's `(IC, t)` text while the chart is a time axis and locked.
    pub time_lock_text: Option<String>,
    /// The compass's mode and its drag.
    pub compass: Compass,
    /// Whether `q₁`'s and `q₂`'s editors are open.
    pub editing: [bool; 2],
    /// The figure's point the right-click menu was opened on, in `(s, t)`.
    pub menu_at: Option<(f64, f64)>,
    /// The open console's top edge, this frame: what the basis editors and the popups are held against (R-463 K2).
    pub console_top: Option<f32>,
    /// The centre-on-pin setting, **Centre on pin when locking** (render_gui_spec §G4): a preference, off by default,
    /// kept with the GUI's settings, never undoable.
    pub centre_on_pin: engine::path::leaf::CentreOnPin,
    /// The saved charts and which is active (render_gui_spec §G2, Save view as chart).
    pub charts: saved::Charts,
    /// The pin the last lock's leaf returned, with the plane and lock it made ([`dispatch::Pinned`]).
    pub pinned: Option<dispatch::Pinned>,
    /// The masses as typed on the free-fall plane, a ratio: the key holds them normalised, and a drag edits one of the
    /// typed values, not the normalised ones, which would move under the pointer. Re-read from the key when the key's
    /// masses are not this ratio's.
    pub masses: [f64; 3],
    /// The Šuvakov plane's middle mass as typed: the key holds it, and a typed value that does not make a key (not
    /// positive, or too small for f32) is kept as typed. Re-read from the key when the key's mass is not this one.
    pub middle_mass: f64,
}

/// Closes the popup of `control`, open, once the console reaches the control: its layer is above the console's, so it
/// would stay over the console and take its clicks with nothing left to show what opened it (R-463 K2). A popup that
/// only hangs over the console from a control that shows stays, or the docked console would shut the panels' longer
/// lists (applied per R-369). The pass is run again, so it is not drawn.
pub fn close_under_console(control: &Response, console_top: Option<f32>) {
    close_when_reached(control, control.rect, console_top);
}

/// Closes the popup of `owner`, open, once the console reaches `control`, what opened it.
pub fn close_when_reached(owner: &Response, control: Rect, console_top: Option<f32>) {
    let popup = egui::Popup::default_response_id(owner);
    if console_top.is_some_and(|top| control_reached(control, top))
        && egui::Popup::is_id_open(&owner.ctx, popup)
    {
        egui::Popup::close_id(&owner.ctx, popup);
        owner.ctx.request_discard("a popup the console reached");
    }
}

/// Whether the console's top edge `top` reaches `control`.
pub fn control_reached(control: Rect, top: f32) -> bool {
    control.max.y > top
}

/// Which of [`Out`]'s lists a route's send went to: [`Out::sends`] reads them back in the order the routes asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sent {
    /// The next of [`Out::edits`].
    Edit,
    /// The next of [`Out::commands`].
    Command,
}

/// What the panel, the compass and the figure ask for in one frame. Every route of the frame reads the state the sends
/// asked before it leave ([`Out::now`]), so two edits of one frame, a key's tilt and the wheel's zoom, both land, the
/// second made on the first's plane, and a drag's frame folds on the state as it stands, not on its press.
#[derive(Debug, Default, PartialEq)]
pub struct Out {
    /// The edits, in order: the app turns each basis edit about the pin while locked ([`Out::sends`]).
    pub edits: Vec<SetField>,
    /// Commands each sent as it is, one history entry: a lock's, a centre on pin's, and a compass drag's frame, made on
    /// the state as it stands and turned about the pin's chart point read when the drag began (R-458 F1).
    pub commands: Vec<Vec<SetField>>,
    /// The resets' commands, also turned about the pin, each sent under a fresh key of its own: one history entry,
    /// whatever else the pointer holds (R-466 K10).
    pub fresh: Vec<Vec<SetField>>,
    /// The change of the active chart asked for: sent after the frame's edits.
    pub chart: Option<saved::Switch>,
    /// The windows to open.
    pub windows: Vec<Window>,
    /// The console's lines for the physical steers refused (R-550).
    pub refusals: Vec<String>,
    /// The notices the app posts to the console as info: a pinned chart's load.
    pub notices: Vec<String>,
    /// The scope the focus goes back to, off a basis editor the console has hidden.
    pub focus: Option<ScopeId>,
    /// Whether a preference changed, so the GUI's settings are saved.
    pub save_settings: bool,
    /// The order the edits and the commands were asked in, as [`Out::edit`], [`Out::command`], [`Out::send_edit`] and
    /// [`Out::send_command`] record it. An edit or a command pushed onto its list directly is not in it, and is sent
    /// after those that are, the edits first.
    pub order: Vec<Sent>,
    /// The active saved chart where it was saved at a tilt, whose frame holds its own angles: the edits that keep the
    /// plane its tilted pair are not read back ([`agreeing_in`]).
    pub tilting: Option<saved::SavedChart>,
}

impl Out {
    /// An edit touching `touch`, recorded in `scratch`'s compass.
    pub fn edit(&mut self, edit: SetField, touch: Option<Touch>, scratch: &mut Scratch) {
        if let Some(touch) = touch {
            scratch.compass.mode = touch;
        }
        self.send_edit(edit);
    }

    /// A command already turned about the pin, touching `touch`, recorded in `scratch`'s compass.
    pub fn command(&mut self, command: Vec<SetField>, touch: Touch, scratch: &mut Scratch) {
        scratch.compass.mode = touch;
        self.send_command(command);
    }

    /// An edit, touching no mode: turned about the pin by the app, against the state the sends before it leave.
    pub fn send_edit(&mut self, edit: SetField) {
        self.edits.push(edit);
        self.order.push(Sent::Edit);
    }

    /// A command, sent as it is, touching no mode.
    pub fn send_command(&mut self, command: Vec<SetField>) {
        self.commands.push(command);
        self.order.push(Sent::Command);
    }

    /// The commands the app sends for the frame's edits and commands, from `sim`, the snapshot's, in the order the
    /// routes asked for them: each edit with its turn about the pin against the state the sends before it leave, one
    /// command ([`commands_about_the_pin`]'s step), each command as it is. Those pushed onto a list directly follow,
    /// the edits first.
    pub fn sends(&self, sim: &SimConfig) -> Vec<Vec<SetField>> {
        let mut state = sim.clone();
        let mut out = Vec::with_capacity(self.edits.len() + self.commands.len());
        let (mut edits, mut commands) = (self.edits.iter(), self.commands.iter());
        let ordered = self.order.iter().filter_map(|sent| match sent {
            Sent::Edit => edits.next().map(|e| (Sent::Edit, std::slice::from_ref(e))),
            Sent::Command => commands.next().map(|c| (Sent::Command, c.as_slice())),
        });
        let ordered: Vec<_> = ordered.collect();
        let rest = edits
            .map(|e| (Sent::Edit, std::slice::from_ref(e)))
            .chain(commands.map(|c| (Sent::Command, c.as_slice())));
        for (sent, edits) in ordered.into_iter().chain(rest) {
            let command = match sent {
                Sent::Edit => edits
                    .iter()
                    .flat_map(|e| turned(e.clone(), &state.plane, &state.lock))
                    .collect(),
                Sent::Command => edits.to_vec(),
            };
            let command = agreeing_in(command, &state, self.tilting.as_ref());
            for edit in &command {
                written(&mut state, edit);
            }
            out.push(command);
        }
        out
    }

    /// The state `sim`, the snapshot's, is in once the frame's sends so far are written: what each route of the frame
    /// reads, so it folds on the state as it stands (the same-frame slips: a frame's keyboard tilt and wheel zoom both
    /// land; a drag folds on the current state).
    pub fn now(&self, sim: &SimConfig) -> SimConfig {
        let mut state = sim.clone();
        if self.edits.is_empty() && self.commands.is_empty() {
            return state;
        }
        for edit in self.sends(sim).iter().flatten() {
            written(&mut state, edit);
        }
        state
    }
}

/// `command`, made against `sim`, with each edit that writes the basis carrying the angles that give it (the rule
/// in `SliceFrame`'s note): where the stored angles no longer give the basis the edit leaves, the edit becomes one of the
/// slice frame with the angles read back from that basis ([`tilt::Angles::read`]), carrying the basis, in the same
/// history entry; any other edit, or one the stored angles still give, as it is. Each edit is read against the state the
/// earlier ones leave.
///
/// The plan is unclear here: a basis no angles give under the map (a typed component off the frame, or under Tip as
/// sheet a basis on one target that is no rigid turn) has no angles that give it. Chose to store the read-back angles
/// then, the reading the panel shows, because the basis is the decoder's and is kept as written; a tilt from there
/// replaces the basis by the one its angles give, as a tilt from such a basis did before the map.
pub fn agreeing(command: Vec<SetField>, sim: &SimConfig) -> Vec<SetField> {
    agreeing_in(command, sim, None)
}

/// [`agreeing`] on a chart saved at a tilt, `chart`: its frame holds the chart's own angles, which no basis on the named
/// axes reads back, so an edit that leaves the plane a zoom of the chart's pair at that frame is kept as it is.
pub fn agreeing_in(
    command: Vec<SetField>,
    sim: &SimConfig,
    chart: Option<&saved::SavedChart>,
) -> Vec<SetField> {
    let mut state = sim.clone();
    command
        .into_iter()
        .map(|edit| {
            let edit = agreed(edit, &state, chart);
            written(&mut state, &edit);
            edit
        })
        .collect()
}

/// [`agreeing`]'s step on one edit against `state`.
fn agreed(edit: SetField, state: &SimConfig, chart: Option<&saved::SavedChart>) -> SetField {
    let (frame, basis, carried) = match &edit.edit {
        Edit::Sim(SimField::Basis { q1, q2 }) => (state.slice.frame, (*q1, *q2), true),
        Edit::Sim(SimField::SliceFrame {
            frame,
            basis: Some(basis),
        }) => (*frame, *basis, true),
        Edit::Sim(SimField::SliceFrame { frame, basis: None }) => {
            (*frame, (state.plane.q1, state.plane.q2), false)
        }
        _ => return edit,
    };
    let mut next = state.clone();
    next.slice.frame = frame;
    (next.plane.q1, next.plane.q2) = basis;
    if chart.is_some_and(|c| c.holds(&next)) {
        return edit;
    }
    let read = tilt::Angles::read(&next);
    if read.tau1.to_bits() == frame.tau1.to_bits() && read.tau2.to_bits() == frame.tau2.to_bits() {
        return edit;
    }
    SetField {
        edit: Edit::Sim(SimField::SliceFrame {
            frame: SliceFrame {
                tau1: read.tau1,
                tau2: read.tau2,
                ..frame
            },
            basis: carried.then_some(basis),
        }),
        no_history: edit.no_history,
    }
}

/// `sim` with `edit` written into it by the state store's own write; a render edit leaves it as it is.
fn written(sim: &mut SimConfig, edit: &SetField) {
    if let Edit::Sim(field) = &edit.edit {
        engine::contract::store::write_sim(sim, field.clone());
    }
}

/// Enter on control `id`, as its click: the panel's, a section's reset and a target dropdown's entry picking that
/// target among them, and the compass's Tilt and Slice.
pub fn activate(id: &str, snapshot: &Snapshot, scratch: &mut Scratch, out: &mut Out) {
    // Each route reads the state the frame's sends so far leave, not the snapshot's ([`Out::now`]).
    let sim = &out.now(&snapshot.sim);
    if compass::pick(id, sim, scratch, out) {
        return;
    }
    if let Some(section) = reset::Section::of(id) {
        out.fresh
            .push(reset::command(scratch.charts.at(sim), section));
        return;
    }
    let view = View::read(sim);
    for (which, entries) in [(Target::X, TILT_X_ENTRIES), (Target::Y, TILT_Y_ENTRIES)] {
        if let Some(to) = entries.iter().position(|e| *e == id) {
            // A target dropdown is Tilt's: picking from it switches the compass to Tilt (R-458 F4).
            scratch.compass.mode = Touch::Tilt;
            let edit = match scratch.charts.tilting(sim) {
                Some(chart) => saved_tilt::pick(chart, sim, which, to),
                None => target_edit(&view, which, to),
            };
            if let Some(edit) = edit {
                out.edit(edit, Some(Touch::Tilt), scratch);
            }
            return;
        }
    }
    match id {
        TILT_MAP_SHEET | TILT_MAP_LEAN => {
            let map = if id == TILT_MAP_SHEET {
                TiltMap::Sheet
            } else {
                TiltMap::Lean
            };
            let edit = match scratch.charts.tilting(sim) {
                Some(chart) => saved_tilt::map(chart, sim, map),
                None => tilt::map_edit(sim, map),
            };
            if let Some(edit) = edit {
                out.edit(edit, Some(Touch::Tilt), scratch);
            }
        }
        PRESET => chart::pick_next(sim, scratch, out),
        saved::SAVE => out.chart = Some(saved::Switch::Save),
        saved::RENAME => chart::begin_rename(sim, scratch),
        saved::DELETE => chart::delete_active(sim, scratch, out),
        UNLOCK => lock::unlock(sim, out),
        CENTRE_ON_PIN => lock::centre_on_pin(sim, scratch, out),
        CENTRE_ON_PIN_SETTING => lock::toggle_setting(scratch, out),
        OPEN_INSPECTOR => lock::open_inspector(&sim.lock, out),
        BUILDER => out.windows.push(Window::ChartBuilder),
        DECODER => out.windows.push(Window::Decoder),
        _ => compass::activate(id, scratch),
    }
}

/// An adjustment of the arrows on one of the panel's values, the figure or the compass, in interaction mode.
pub fn adjust(adjust: &Adjust, snapshot: &Snapshot, scratch: &mut Scratch, out: &mut Out) {
    // Each route reads the state the frame's sends so far leave, not the snapshot's ([`Out::now`]).
    let sim = &out.now(&snapshot.sim);
    let plane = &sim.plane;
    let step = adjust.delta();
    let (range, octaves, degrees, view_fraction) = match step {
        Base::OfRange(f) => (f, 0.0, 0.0, 0.0),
        Base::Log2(f) => (0.0, f, 0.0, 0.0),
        Base::Degrees(f) => (0.0, 0.0, f, 0.0),
        Base::OfView(f) => (0.0, 0.0, 0.0, f),
    };
    let id = adjust.scope;
    let span = 2.0 * Z0_HALF_RANGE;
    if let Some(i) = SLIDERS.iter().position(|s| *s == id) {
        let value = plane.z0[i] + range * span;
        let edit = dispatch::one(plane, Class::Control { k: i, value });
        out.edit(edit, Some(Touch::Slice), scratch);
        return;
    }
    for (components, which) in [(Q1_COMPONENTS, 0), (Q2_COMPONENTS, 1)] {
        if let Some(i) = components.iter().position(|s| *s == id) {
            let (mut q1, mut q2) = (plane.q1, plane.q2);
            [&mut q1, &mut q2][which][i] += range * 2.0 * Q_HALF_RANGE;
            out.edit(plane_edit(sim, (q1, q2)), None, scratch);
            return;
        }
    }
    let view = View::read(sim);
    match id {
        CENTRE_U => out.edit(
            dispatch::one(
                plane,
                Class::Pan {
                    ds: view_fraction,
                    dt: 0.0,
                },
            ),
            None,
            scratch,
        ),
        CENTRE_V => out.edit(
            dispatch::one(
                plane,
                Class::Pan {
                    ds: 0.0,
                    dt: view_fraction,
                },
            ),
            None,
            scratch,
        ),
        ZOOM => out.edit(navigate::zoom_by(plane, octaves), None, scratch),
        TAU1 | TAU2 | GAMMA => {
            let edit = match scratch.charts.tilting(sim) {
                Some(_) if id == GAMMA => None,
                Some(chart) => {
                    let mut to = saved::own_angles(&scratch.charts, sim);
                    to.turn(id, degrees, sim.slice.frame.tilt_map);
                    saved_tilt::turn(chart, sim, to.tau1, to.tau2)
                }
                None => {
                    let mut to = tilt::Angles::read(sim);
                    to.turn(id, degrees, view.map);
                    Some(dispatch::one(plane, Class::Tilt { from: view, to }))
                }
            };
            if let Some(edit) = edit {
                out.edit(edit, Some(Touch::Tilt), scratch);
            }
        }
        crate::explore::FIGURE => navigate::pan_by_keys(adjust, plane, view_fraction, scratch, out),
        crate::explore::COMPASS_VIEW => compass::adjust(adjust, sim, scratch, out),
        _ => {}
    }
}

/// What the panel draws from, and what it records into.
pub struct Panel<'a> {
    /// The latest snapshot.
    pub snapshot: &'a Snapshot,
    /// The scratch state.
    pub scratch: &'a mut Scratch,
    /// The keyboard layer, for the places of the controls.
    pub keyboard: &'a mut Keyboard,
    /// The focus path.
    pub focus: &'a [String],
    /// What the controls ask for.
    pub out: &'a mut Out,
}

impl Panel<'_> {
    /// Places control `id` at `response`, its rect cut to the panel's.
    pub fn place(&mut self, id: ScopeId, response: &Response, clip: Rect) {
        let mut placed = response.clone();
        placed.rect = response.rect.intersect(clip);
        self.keyboard.place_widget(id, &placed);
    }

    /// Whether the focus is at `id` or inside it.
    pub fn focus_in(&self, id: &str) -> bool {
        self.focus.iter().any(|f| f == id)
    }
}

/// The panel's title and section headers' text.
pub const TITLE: &str = "Manifold view";
/// The sections' titles, in order.
pub const SECTION_TITLES: [&str; 4] = ["Chart", "Navigate", "Slice centre", "Tilt"];

/// Draws the panel in `rect`.
pub fn show(ui: &mut Ui, rect: Rect, panel: &mut Panel<'_>) {
    let visuals = ui.visuals().clone();
    ui.painter().rect_filled(rect, 0.0, visuals.panel_fill);
    ui.painter().rect_stroke(
        rect,
        0.0,
        visuals.widgets.noninteractive.bg_stroke,
        egui::StrokeKind::Inside,
    );
    let body = rect.shrink(MARGIN);
    let mut title = ui.new_child(UiBuilder::new().max_rect(body));
    title.spacing_mut().item_spacing.y = 2.0;
    title.label(RichText::new(TITLE).heading());
    panel.keyboard.place(crate::explore::MANIFOLD_VIEW, rect);
    let h = row_height(rect);
    let [chart_rect, navigate_rect, centre_rect, slice_rect] = sections(rect);
    let no_slice = has_no_slice(&panel.snapshot.sim);
    for (k, ((id, _), section)) in crate::explore::MANIFOLD_SECTIONS
        .iter()
        .zip(sections(rect))
        .enumerate()
    {
        // The slice sections that are not drawn have no place: the keyboard cannot land on them.
        if !(no_slice && k >= 2) {
            panel.keyboard.place(id, section);
        }
    }
    let clip = rect;
    chart::show(ui, chart_rect, h, clip, panel);
    navigate::show(ui, navigate_rect, h, clip, panel);
    if no_slice {
        header(ui, centre_rect, h, SECTION_TITLES[2], NO_SLICE_CENTRE);
        header(ui, slice_rect, h, SECTION_TITLES[3], NO_TILT);
        return;
    }
    centre::show(ui, centre_rect, h, clip, panel);
    match panel.snapshot.sim.chart.id.tiltable() {
        true => curved_tilt::show(ui, slice_rect, h, clip, panel),
        false => tilt::show(ui, slice_rect, h, clip, panel),
    }
}

/// The note beside Slice centre's heading where the chart has no slice.
pub const NO_SLICE_CENTRE: &str = "none: every start is at rest, set by the window";
/// The note beside Tilt's heading where the chart has no slice.
pub const NO_TILT: &str = "none: the plane is the chart's own";

/// Whether `sim`'s chart has no slice through the eight latent coordinates, so Slice centre and Tilt, which edit the
/// latent plane, have nothing to edit: the free-fall plane places body 2 directly, its masses a part of the key, the
/// side-ratio plane places the three bodies by their sides, its masses likewise, and the Šuvakov plane reads the outer
/// bodies' velocity, its middle mass a part of the key.
pub fn has_no_slice(sim: &SimConfig) -> bool {
    matches!(
        sim.chart.id,
        ChartId::ThirdBody { .. } | ChartId::SideRatio { .. } | ChartId::SuvakovPlane { .. }
    )
}

/// Draws a section's header in row 0 of `section`: its title, and a weak note beside it.
pub fn header(ui: &mut Ui, section: Rect, h: f32, title: &str, note: &str) {
    title_in(ui, row(section, h, 0), title, note);
}

/// Draws `title`, and a weak note beside it, in `rect`; the note gives way to what is beside it in the row.
fn title_in(ui: &mut Ui, rect: Rect, title: &str, note: &str) {
    let mut row = row_ui(ui, rect);
    row.label(RichText::new(title).strong());
    if !note.is_empty() {
        row.add_space(8.0);
        row.add(Label::new(RichText::new(note).weak().small()).truncate());
    }
}

/// Draws `section`'s header in row 0 of `rect`, with its title, a weak note and the section's reset at its right end (R-466 K6), dimmed at home
/// (K11): a click on it is its command.
pub fn header_with_reset(
    ui: &mut Ui,
    rect: Rect,
    h: f32,
    clip: Rect,
    note: &str,
    section: reset::Section,
    panel: &mut Panel<'_>,
) {
    let line = row(rect, h, 0);
    let mut right = ui.new_child(
        UiBuilder::new()
            .max_rect(line)
            .layout(EguiLayout::right_to_left(Align::Center)),
    );
    let at = panel.scratch.charts.at(&panel.snapshot.sim);
    let button = right
        .add_enabled(
            reset::enabled(at, section),
            Button::new(reset::RESET).small(),
        )
        .on_hover_text(section.tooltip())
        .on_disabled_hover_text(reset::dimmed_because(at));
    if button.clicked() {
        panel.out.fresh.push(reset::command(at, section));
    }
    panel.place(section.scope(), &button, clip);
    let left = Rect::from_min_max(line.min, pos2(button.rect.min.x, line.max.y));
    title_in(ui, left, section.title(), note);
}

#[cfg(test)]
mod no_slice_tests {
    use super::*;
    use crate::tests::support::{frame_texts, headless, rejects, state};
    use engine::outcome_presets::Preset;

    // Pass criteria, written before the run. On the free-fall plane the panel has no Slice centre sliders and no Tilt
    // sliders (no `z_q3` row, no `τ₁`), and says so beside each heading; on the latent chart both are there and the
    // notes are not. Control: the check "the sliders are absent" fails on the latent chart.
    fn texts_of(sim: SimConfig) -> Vec<String> {
        let (_, render) = state(0.0);
        let mut app = crate::app::App::new(
            crate::side::RealSide::new(sim, render),
            crate::tests::support::FORMAT,
        );
        frame_texts(&mut headless(), &mut app)
    }

    fn check_absent(texts: &[String]) {
        for name in ["z_q3", "τ₁", "tilt τ₁ into"] {
            assert!(
                !texts.iter().any(|t| t == name),
                "`{name}` is on the panel of a chart with no slice"
            );
        }
    }

    #[test]
    fn the_free_fall_plane_has_no_slice_centre_or_tilt() {
        assert!(has_no_slice(&Preset::FreeFall.sim()));
        assert!(!has_no_slice(&state(0.0).0));
        let free_fall = texts_of(Preset::FreeFall.sim());
        check_absent(&free_fall);
        assert!(
            free_fall.iter().any(|t| t.contains(NO_SLICE_CENTRE)),
            "no note beside Slice centre in {free_fall:?}"
        );
        let latent = texts_of(state(0.0).0);
        assert!(
            latent.iter().any(|t| t == "z_q3"),
            "the latent panel has its sliders"
        );
        rejects("the latent chart's panel", || check_absent(&latent));
    }
}
