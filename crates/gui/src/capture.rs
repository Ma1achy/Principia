//! The headless capture mode (R-274; RQ-253): `gui capture --screen <screen> --steps <steps> --out <dir>` runs the app
//! on the mock, its clock frozen (RQ-246), in the screen's mode (`01_main` Explore, `02_stain` Stain), plays the
//! steps, renders the screen offscreen at 01_main.png's 2160 × 1350 pixels, and writes `capture.png` and `names.json`, each accessible name with its rect in pixels, for R-275.
//! The screenshot runner spawns it as a separate process, as `gate` spawns validation's binary: no crate depends on
//! `gui` (systems_architecture §7.1). Always compiled, as the mock is (RQ-252).

use std::fs;
use std::path::Path;

use eframe::egui::{self, Event, Key, Modifiers, PointerButton};
use eframe::egui_wgpu;
use engine::contract::canvas::Canvas;

use crate::headless::{Headless, Name};
use crate::layout::Layout;
use crate::side::{EngineSide, Refinement};

/// The file the capture is written to, in the output directory.
pub const CAPTURE: &str = "capture.png";
/// The file the names are written to, in the output directory.
pub const NAMES: &str = "names.json";
/// The screens the capture mode renders.
pub const SCREENS: &[&str] = &["01_main", "02_stain", "10_measure"];
/// The capture's size: 01_main.png's, in pixels.
pub const SIZE: [u32; 2] = [2160, 1350];
/// The capture's pixels per point, set to match the artboard's text (the gui reviewer's, recorded in the PR).
pub const PIXELS_PER_POINT: f32 = 1.5;
/// The capture's target format: gamma-space, as the window's surface is (egui-wgpu prefers a non-sRGB one).
pub const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// One step, from the closed list (RQ-253).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Press F3.
    F3,
    /// Turn Listen on in the Trajectory panel.
    Listen,
    /// Put the Listen window's controls above its readouts.
    ListenControls,
    /// Put the known orbits, the sweep and the readouts above the plots.
    ListenReadout,
    /// The same, wheeled down to the voices' rows.
    ListenVoices,
    /// Hold the cursor on a run that is bounded at the map's horizon and goes on to Listen's.
    ListenHold,
    /// Pin a known orbit from the Listen window.
    ListenKnown(crate::listen::known::Known),
    /// Make the mock raise a warning.
    RaiseWarning,
    /// Make the mock raise an error.
    RaiseError,
    /// Click the footer.
    ClickFooter,
    /// Press Tab.
    Tab,
    /// Press Shift+Tab.
    ShiftTab,
    /// Press Enter.
    Enter,
    /// Press Esc.
    Escape,
    /// Press ↑.
    ArrowUp,
    /// Press ↓.
    ArrowDown,
    /// Press ←.
    ArrowLeft,
    /// Press →.
    ArrowRight,
    /// Press `?` (Shift+/).
    Shortcuts,
    /// Press Shift+↑.
    ShiftArrowUp,
    /// Press Shift+→.
    ShiftArrowRight,
    /// Press K with the pointer over the figure at [`LOCK_AT`]: lock there (render_gui_spec §G4).
    Lock,
    /// Move the pointer over the figure at [`HOVER_AT`]: the hover path and label (render_gui_spec §G2).
    Hover,
    /// Press Alt+1: toggle quad lines (Overlays ▾).
    Alt1,
    /// Press Space: play in Time, keep the orbit in the Figure.
    Space,
    /// Scrub Time's playhead to `t`, one manual edit as the scrubber's: the figure re-integrated there.
    Scrub(u32),
    /// Scrub Time's playhead to `t` and shoot while the figure re-integrates there: Time reads "refining · N%" and
    /// the field is not settled, so the shot is not refused for it.
    Scrubbing(u32),
    /// Click the mock's colour node's title on the Stain page's canvas ([`node_point`]): select it.
    ClickNode,
    /// Set the plane to R-451 B8's case [`CompassCase`] through the contract, and the compass's mode to the case's.
    Compass(CompassCase),
    /// Apply links off the default through the contract (the masses on stick-breaking, the momenta's `q_max` at 3),
    /// stage the α row on tanh, and open the Decoder window.
    Decoder,
    /// Show this view on the Stain canvas, as its toggle's button does.
    View(crate::stain::View),
    /// Open the Edit WGSL dialog on the node selected.
    EditWgsl,
    /// Click the mock's brightness node's title on the Stain canvas ([`brightness_point`]) and press Delete: it is set
    /// to None and drawn ghosted.
    RemoveBrightness,
    /// Click the middle of the wire from the colour node to the combiner ([`wire_point`]): the wire is selected.
    SelectWire,
    /// Right-click empty canvas on the Stain page ([`palette_point`]): the node palette opens.
    OpenPalette,
    /// Click the stain's first map node's title, then its second's with Shift held.
    SelectMaps,
    /// Put a comment round the selection and title it.
    Comment,
    /// Double-click the wire into `OUT`.
    Reroute,
    /// Click the collapse triangle of the stain's combiner.
    Collapse,
    /// Copy the selection, and paste it on empty canvas below the nodes.
    CopyPaste,
    /// Right-click the stain's first map node's title.
    NodeMenu,
    /// Open the Run window on its Refinement section and apply the case's quality choice.
    Run(RunCase),
    /// Select the tier on the Run window's quality selector, the window left as it is: the picture at that tier's `E`.
    Tier(engine::field::ensemble::Tier),
    /// Turn the unresolved overlay on, the other overlays as they are: its outlines and its readout.
    Unresolved,
    /// Ask for the State map stain: the legend's Chart position block (state map SM9).
    StateMap,
    /// Turn the quad debug overlay off (`--quad` turns it on), the other overlays as they are: a shot at a small quad
    /// with no quad lines, labels or status line.
    QuadOverlayOff,
    /// Pin the IC under [`HOVER_AT`] and open the Inspector on it, pane 1 as the case sets it.
    Inspector(InspectorCase),
    /// Open Export & share and press Save PNG…, the file [`EXPORT_FILE`] in the temporary directory.
    Export,
    /// Enter present mode, as Export & share's Present does.
    Present,
    /// The Run window's finer levels at rest off: the field at the screen's level. Applied before the first settle,
    /// as [`Step::Tier`] is.
    RefineOff,
}

/// The file the `export` step's Save PNG… writes, in the temporary directory, its extension the control's.
pub const EXPORT_FILE: &str = "principia-capture-export";

/// The Inspector's pane 1 cases (05_inspectors).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InspectorCase {
    /// `inspector_pane1`: the IC as the pinned pixel gives it, its velocities drawn.
    Pane1,
    /// `inspector_fit_large`: the same shape at 10⁴ times the size.
    FitLarge,
    /// `inspector_fit_small`: the same shape at 10⁻⁴ times the size.
    FitSmall,
    /// `inspector_pane2_bodies`: the canonical pane as bodies with momentum arrows, the IC moved off its canonical
    /// gauge so the two panes differ.
    Pane2Bodies,
    /// `inspector_pane2_sphere`: the canonical pane as the shape sphere, the IC in the lower hemisphere.
    Pane2Sphere,
    /// `inspector_ghost_stage1` to `4`: the gauge ghost held after step 1 to 4 (translate, boost, rotate, scale).
    GhostStage(usize),
    /// `inspector_pane3`: the pinned pixel's orbit in real space, the cursor halfway along it.
    Pane3,
    /// `inspector_readouts`: the readout row and the plots, the cursor halfway, scrolled to the plots.
    Readouts,
    /// `inspector_measurements`: the measurement panel, class and gauge.
    Measurements,
    /// `inspector_scalar_readout`: the scalar readout at the cursor, halfway.
    ScalarReadout,
    /// `inspector_placement`: Create & locate, the IC marked on the figure, its placement and route.
    Placement,
    /// `inspector_precision`: the CPU f64 / GPU f32 comparison, once delivered: the f32 run dashed over the f64 one on
    /// pane 2's sphere and in pane 3.
    Precision,
    /// `constructor_upper`, `constructor_lower` and `constructor_equator`: pane 2's sphere as the constructor, the IC's
    /// shape set to an upper-half point, its mirror place `(θ, π − φ)` in the lower half, and the equator, as a drag of
    /// the point sets it.
    Constructor(Hemisphere),
}

/// Where a constructor case puts the point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hemisphere {
    /// `(θ, φ) = (115°, 46°)`.
    Upper,
    /// `(115°, 134°)`: the upper case's mirror place, the triangle flipped.
    Lower,
    /// `(115°, 90°)`: collinear, the marker on the point.
    Equator,
}

impl Hemisphere {
    /// The case's `(θ, φ)`, in radians.
    pub fn angles(self) -> (f64, f64) {
        let phi = match self {
            Self::Upper => 0.8,
            Self::Lower => std::f64::consts::PI - 0.8,
            Self::Equator => std::f64::consts::FRAC_PI_2,
        };
        (2.0, phi)
    }
}

impl InspectorCase {
    /// The scale of the bodies' positions the case draws at.
    pub fn scale(self) -> f64 {
        match self {
            Self::Pane1
            | Self::Pane2Bodies
            | Self::Pane2Sphere
            | Self::GhostStage(_)
            | Self::Constructor(_)
            | Self::Pane3
            | Self::Readouts
            | Self::Measurements
            | Self::ScalarReadout
            | Self::Placement
            | Self::Precision => 1.0,
            Self::FitLarge => 1e4,
            Self::FitSmall => 1e-4,
        }
    }
}

/// Opens the Inspector on the IC at the figure point `at` and sets pane 1 as `case` does: bodies given the velocities
/// a pixel at rest has none of (an arrow to see), then their positions scaled; the orbit integrated for what was set.
pub fn inspector_case<S: crate::side::EngineSide>(
    app: &mut crate::app::App<S>,
    headless: &mut Headless,
    at: [f64; 2],
    case: InspectorCase,
) {
    use crate::windows::inspector::{self, timeline};
    let ctx = headless.ctx.clone();
    app.pin_at(at);
    app.open_window(&ctx, engine::contract::view_ui::Window::Inspector, None);
    // The orbit cases show the pinned pixel as `computeIC` gives it, its F₂ word included, the cursor halfway along
    // it and the window scrolled to the case's section.
    let section = match case {
        InspectorCase::Pane3 => Some(inspector::PANES),
        InspectorCase::Readouts => Some(inspector::PLOTS),
        InspectorCase::Measurements => Some(inspector::MEASUREMENTS),
        InspectorCase::ScalarReadout => Some(inspector::AT_CURSOR),
        InspectorCase::Placement => Some(inspector::PLACEMENT),
        InspectorCase::Precision => Some(inspector::PANES),
        _ => None,
    };
    if case == InspectorCase::Placement {
        app.windows.inspector.create = true;
        if let Some(z) = app.windows.inspector.locate_z() {
            app.windows
                .inspector
                .outbox
                .push(inspector::create_locate::Locate::Mark(z));
        }
    }
    if case == InspectorCase::Precision {
        // The Inspect tab, its panes in view: the f32 run dashed over the f64 one on the sphere and in real space.
        app.windows.inspector.create = false;
        app.windows.inspector.sphere = true;
        // The comparison is marched off the frame; the frames run until it is delivered.
        let until = std::time::Instant::now() + std::time::Duration::from_secs(300);
        while app.windows.inspector.comparison.is_none() && std::time::Instant::now() < until {
            let _ = headless.frame(app, Vec::new());
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }
    if let Some(section) = section {
        let orbit = app.windows.inspector.orbit.as_ref();
        let half = 0.5 * timeline::span(orbit);
        timeline::scrub(&mut app.view.inspector.t_cursor, half, orbit);
        app.view.focus.path = vec![inspector::WINDOW.to_owned(), section.to_owned()];
        for _ in 0..RUN_SETTLE_FRAMES {
            let _ = headless.frame(app, Vec::new());
        }
        return;
    }
    let inspector = &mut app.windows.inspector;
    if let Some(ic) = &mut inspector.ic {
        if ic.v.iter().flatten().all(|v| v.abs() < 1e-9) {
            ic.v = [[0.35, 0.1], [-0.2, 0.3], [0.05, -0.4]];
        }
        let k = case.scale();
        ic.r = ic.r.map(|r| r.map(|x| x * k));
        // The pane 2 and ghost cases show what the gauge removes, so the IC is moved off the canonical gauge by the
        // four handles: translated, boosted, turned and scaled.
        if matches!(
            case,
            InspectorCase::Pane2Bodies
                | InspectorCase::Pane2Sphere
                | InspectorCase::GhostStage(_)
                | InspectorCase::Constructor(_)
        ) {
            ic.translate([0.6, -0.4]);
            ic.boost([0.25, 0.15]);
            ic.rotate(0.7, [0.0, 0.0]);
            ic.scale(2.5, [0.0, 0.0]);
        }
        // A clockwise IC for the sphere: its point is in the lower half.
        if case == InspectorCase::Pane2Sphere {
            for r in &mut ic.r {
                r[1] = -r[1];
            }
            for v in &mut ic.v {
                v[1] = -v[1];
            }
            inspector.sphere = true;
        }
        if let InspectorCase::Constructor(place) = case {
            let (theta, phi) = place.angles();
            let n = engine::inspector::constructor::n_at(theta, phi);
            let c = &mut inspector.constructor;
            let along = c.frame.of(ic);
            if let Some(next) = c.frame.place(ic, n, along) {
                c.before = Some(*ic);
                c.along = along;
                *ic = next;
            }
            inspector.sphere = true;
        }
        if let InspectorCase::GhostStage(stage) = case {
            inspector.ghost = true;
            inspector.ghost_stage = Some(stage);
        }
        inspector.edit.stale = true;
    }
}

/// The Run window's quality cases: what the selector and its fields show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunCase {
    /// `run_quality_high`: High selected, its values greyed in the fields.
    High,
    /// `run_edit_e`: `E` typed as 5, which switches to Custom with the other values kept.
    EditE,
    /// `run_on_gpu`: the field's quads switched to the GPU, the focus on the switch.
    OnGpu,
    /// `run_low_addons`: Low selected with both add-ons on, spread copy and FTLE, the focus on FTLE, the last row.
    LowAddons,
}

/// R-451 B8's golden cases of the compass's cube: the plane the case sets, in the mock preset's frame `(e_a, e_b, e_d)`,
/// and the compass's mode. A step sets each through the contract, as typing the values into the Manifold view's fields
/// would, so a capture shows the case exactly (TASK-M6-33).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompassCase {
    /// `mock_compass_cube_slice`: slice mode, `τ₁ = τ₂ = γ = 0`, `z₀` +0.25 of range on `e_d` and 0 on `e_a`, `e_b`.
    Slice,
    /// `mock_compass_cube_tilt_0`: tilt mode, every angle 0, `z₀ = 0` on the frame.
    Tilt0,
    /// `mock_compass_cube_tilt_rect`: tilt mode, `τ₁ = 30°`, `τ₂ = γ = 0`, `z₀ = 0` on the frame.
    TiltRect,
    /// `mock_compass_cube_tilt_hex`: tilt mode, `τ₁ = τ₂ = 45°`, `γ = 0`, `z₀ = 0` on the frame.
    TiltHex,
    /// `mock_compass_cube_third_axis`: tilt mode, `τ₁ = 0`, `τ₂ = 15°`, `γ = 0`, `X = z_q3`, `Y = z_μ1`, `z₀ = 0` on the
    /// frame: the third axis shows Y (R-459).
    ThirdAxis,
    /// `mock_compass_cube_badge`: tilt mode, `τ₁ = 20°`, `τ₂ = 15°`, `γ = 0`, `X = z_q3`, `Y = z_μ1`, `z₀ = 0` on the
    /// frame: the third axis shows X, with the badge (R-459).
    Badge,
}

impl CompassCase {
    /// The case's `(τ₁, τ₂, γ)` in degrees, `z₀`'s component on `e_d` over the half-range, and the compass's mode.
    pub fn parameters(self) -> ((f64, f64, f64), f64, crate::explore::manifold_view::Touch) {
        use crate::explore::manifold_view::Touch;
        match self {
            CompassCase::Slice => ((0.0, 0.0, 0.0), 0.25, Touch::Slice),
            CompassCase::Tilt0 => ((0.0, 0.0, 0.0), 0.0, Touch::Tilt),
            CompassCase::TiltRect => ((30.0, 0.0, 0.0), 0.0, Touch::Tilt),
            CompassCase::TiltHex => ((45.0, 45.0, 0.0), 0.0, Touch::Tilt),
            CompassCase::ThirdAxis => ((0.0, 15.0, 0.0), 0.0, Touch::Tilt),
            CompassCase::Badge => ((20.0, 15.0, 0.0), 0.0, Touch::Tilt),
        }
    }

    /// The edits setting the case on `sim`'s chart: `z₀` with its components on `e_a`, `e_b` and the case's targets set to
    /// 0 and on `e_d` to the case's, then one edit of the slice frame, its angles the case's as set and, for the cases
    /// that pick it, `Y = z_μ1`, carrying the basis at the case's angles under the frame's map, its scale kept.
    pub fn edits(
        self,
        sim: &engine::contract::sim_config::SimConfig,
    ) -> [engine::contract::set_field::SetField; 2] {
        use crate::explore::manifold_view::tilt::Angles;
        use crate::explore::manifold_view::{frame_edit, z0_edit, View, Z0_HALF_RANGE};
        let ((tau1, tau2, gamma), depth, _) = self.parameters();
        let mut view = View::read(sim);
        let picks = matches!(self, CompassCase::ThirdAxis | CompassCase::Badge);
        if picks {
            view.y = crate::explore::manifold_view::AXES
                .iter()
                .position(|name| *name == "z_μ1")
                .expect("z_μ1 is a latent dimension");
        }
        let mut z0 = sim.plane.z0;
        z0[view.a] = 0.0;
        z0[view.b] = 0.0;
        z0[view.x] = 0.0;
        z0[view.y] = 0.0;
        z0[view.d] = depth * Z0_HALF_RANGE;
        let basis = Angles { tau1, tau2, gamma }.apply(view).basis();
        // The angles are stored as set beside the basis, one edit, as the Tilt section's sliders send them.
        let frame = engine::contract::sim_config::SliceFrame {
            tau1,
            tau2,
            ..view.frame()
        };
        [z0_edit(z0), frame_edit(frame, Some(basis))]
    }
}

/// The most frames the capture runs after its steps for the compass to come to rest (R-451 B4): its easing reaches its
/// target within [`crate::explore::compass::EASE_SNAP`] in under 100 frames of the headless step.
pub const SETTLE_FRAMES: usize = 400;

/// Where the `hover` step puts the pointer, `(s, t)` of the figure, `t` Y-up: left of the centre, as 01_main.png's
/// cursor.
pub const HOVER_AT: (f32, f32) = (0.57, 0.55);

/// The point the `hover` step moves to, on `figure`: [`HOVER_AT`].
pub fn hover_point(figure: egui::Rect) -> egui::Pos2 {
    egui::pos2(
        figure.min.x + figure.width() * HOVER_AT.0,
        figure.max.y - figure.height() * HOVER_AT.1,
    )
}

/// Where the `lock` step locks, `(s, t)` of the figure, `t` Y-up: off the centre, so the pin shows where it was pressed.
pub const LOCK_AT: (f32, f32) = (0.35, 0.6);

/// The steps by name: the closed list (RQ-253), with the keyboard's keys (TASK-M6-25), the Manifold view's
/// (TASK-M6-26), the hover, Alt+1 and Space (TASK-M6-27), and R-451 B8's compass cases (TASK-M6-33).
pub const STEPS: [(&str, Step); 78] = [
    ("state_map", Step::StateMap),
    ("quad_overlay_off", Step::QuadOverlayOff),
    ("f3", Step::F3),
    ("raise_warning", Step::RaiseWarning),
    ("raise_error", Step::RaiseError),
    ("click_footer", Step::ClickFooter),
    ("tab", Step::Tab),
    ("shift_tab", Step::ShiftTab),
    ("enter", Step::Enter),
    ("escape", Step::Escape),
    ("arrow_up", Step::ArrowUp),
    ("arrow_down", Step::ArrowDown),
    ("arrow_left", Step::ArrowLeft),
    ("arrow_right", Step::ArrowRight),
    ("shortcuts", Step::Shortcuts),
    ("shift_arrow_up", Step::ShiftArrowUp),
    ("shift_arrow_right", Step::ShiftArrowRight),
    ("lock", Step::Lock),
    ("hover", Step::Hover),
    ("alt_1", Step::Alt1),
    ("space", Step::Space),
    ("scrub_10", Step::Scrub(10)),
    ("scrub_25", Step::Scrub(25)),
    ("scrubbing_10", Step::Scrubbing(10)),
    ("click_node", Step::ClickNode),
    ("compass_case_slice", Step::Compass(CompassCase::Slice)),
    ("compass_case_tilt_0", Step::Compass(CompassCase::Tilt0)),
    (
        "compass_case_tilt_rect",
        Step::Compass(CompassCase::TiltRect),
    ),
    ("compass_case_tilt_hex", Step::Compass(CompassCase::TiltHex)),
    (
        "compass_case_third_axis",
        Step::Compass(CompassCase::ThirdAxis),
    ),
    ("compass_case_badge", Step::Compass(CompassCase::Badge)),
    ("decoder", Step::Decoder),
    ("pipeline_wgsl", Step::View(crate::stain::View::Pipeline)),
    ("edit_wgsl", Step::EditWgsl),
    ("remove_brightness", Step::RemoveBrightness),
    ("select_wire", Step::SelectWire),
    ("open_palette", Step::OpenPalette),
    ("select_maps", Step::SelectMaps),
    ("comment", Step::Comment),
    ("reroute", Step::Reroute),
    ("collapse", Step::Collapse),
    ("copy_paste", Step::CopyPaste),
    ("node_menu", Step::NodeMenu),
    ("run_quality_high", Step::Run(RunCase::High)),
    ("run_edit_e", Step::Run(RunCase::EditE)),
    ("tier_low", Step::Tier(engine::field::ensemble::Tier::Low)),
    ("tier_high", Step::Tier(engine::field::ensemble::Tier::High)),
    ("unresolved", Step::Unresolved),
    ("export", Step::Export),
    ("present", Step::Present),
    ("refine_off", Step::RefineOff),
    ("run_on_gpu", Step::Run(RunCase::OnGpu)),
    ("run_low_addons", Step::Run(RunCase::LowAddons)),
    ("listen", Step::Listen),
    ("listen_controls", Step::ListenControls),
    ("listen_readout", Step::ListenReadout),
    ("listen_voices", Step::ListenVoices),
    ("listen_hold", Step::ListenHold),
    (
        "listen_eight",
        Step::ListenKnown(crate::listen::known::Known::Eight),
    ),
    (
        "listen_burrau",
        Step::ListenKnown(crate::listen::known::Known::Burrau),
    ),
    ("inspector_pane1", Step::Inspector(InspectorCase::Pane1)),
    (
        "inspector_fit_large",
        Step::Inspector(InspectorCase::FitLarge),
    ),
    (
        "inspector_fit_small",
        Step::Inspector(InspectorCase::FitSmall),
    ),
    (
        "inspector_pane2_bodies",
        Step::Inspector(InspectorCase::Pane2Bodies),
    ),
    (
        "inspector_pane2_sphere",
        Step::Inspector(InspectorCase::Pane2Sphere),
    ),
    (
        "inspector_ghost_stage1",
        Step::Inspector(InspectorCase::GhostStage(1)),
    ),
    (
        "inspector_ghost_stage2",
        Step::Inspector(InspectorCase::GhostStage(2)),
    ),
    (
        "inspector_ghost_stage3",
        Step::Inspector(InspectorCase::GhostStage(3)),
    ),
    (
        "inspector_ghost_stage4",
        Step::Inspector(InspectorCase::GhostStage(4)),
    ),
    ("inspector_pane3", Step::Inspector(InspectorCase::Pane3)),
    (
        "inspector_readouts",
        Step::Inspector(InspectorCase::Readouts),
    ),
    (
        "inspector_measurements",
        Step::Inspector(InspectorCase::Measurements),
    ),
    (
        "inspector_scalar_readout",
        Step::Inspector(InspectorCase::ScalarReadout),
    ),
    (
        "inspector_placement",
        Step::Inspector(InspectorCase::Placement),
    ),
    (
        "inspector_precision",
        Step::Inspector(InspectorCase::Precision),
    ),
    (
        "constructor_upper",
        Step::Inspector(InspectorCase::Constructor(Hemisphere::Upper)),
    ),
    (
        "constructor_lower",
        Step::Inspector(InspectorCase::Constructor(Hemisphere::Lower)),
    ),
    (
        "constructor_equator",
        Step::Inspector(InspectorCase::Constructor(Hemisphere::Equator)),
    ),
];

impl Step {
    /// The step named `name`.
    pub fn parse(name: &str) -> Result<Self, String> {
        STEPS
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, step)| *step)
            .ok_or_else(|| {
                let names: Vec<&str> = STEPS.iter().map(|(n, _)| *n).collect();
                format!("no step `{name}`: the steps are {}", names.join(", "))
            })
    }

    /// The steps of a comma-separated list; an empty list has none.
    pub fn parse_list(list: &str) -> Result<Vec<Self>, String> {
        list.split(',')
            .filter(|s| !s.is_empty())
            .map(Step::parse)
            .collect()
    }
}

/// The frames a `run_*` step runs after it: the new window's sizing pass, then the scroll to the focused field.
pub const RUN_SETTLE_FRAMES: usize = 8;

/// The `run_*` steps: the Run window opened, the case's quality choice applied, and the focus on the Custom frame's
/// FTLE, then [`RUN_SETTLE_FRAMES`] frames so the window has scrolled to the Refinement section before the capture.
pub fn run_case<S: crate::side::EngineSide>(
    app: &mut crate::app::App<S>,
    headless: &mut Headless,
    case: RunCase,
) {
    use crate::windows::quality::{Knob, Mode};
    use crate::windows::run;
    use engine::contract::view_ui::Window;
    if !app.is_open(Window::Run) {
        let ctx = headless.ctx.clone();
        app.open_window(&ctx, Window::Run, None);
    }
    let q = &mut app.windows.run.quality;
    let focus = match case {
        RunCase::High => {
            q.select(Mode::Tier(engine::field::ensemble::Tier::High));
            [run::REFINEMENT, run::FTLE]
        }
        RunCase::EditE => {
            q.touch(Knob::E, "5");
            [run::REFINEMENT, run::FTLE]
        }
        RunCase::OnGpu => {
            app.windows.run.gpu = true;
            [run::QUAD, run::COMPUTE_ON[1].0]
        }
        RunCase::LowAddons => {
            use crate::windows::quality::Addon;
            q.select(Mode::Tier(engine::field::ensemble::Tier::Low));
            q.set_addon(Addon::SpreadCopy, true);
            let addons = q.set_addon(Addon::Ftle, true);
            app.set_field(engine::contract::set_field::SetField {
                edit: engine::contract::set_field::Edit::Sim(
                    engine::contract::set_field::SimField::Quality(addons),
                ),
                no_history: false,
            });
            [run::REFINEMENT, run::FTLE_ADDON]
        }
    };
    app.view.focus.path = vec![
        run::WINDOW.to_owned(),
        focus[0].to_owned(),
        focus[1].to_owned(),
    ];
    for _ in 0..RUN_SETTLE_FRAMES {
        let _ = headless.frame(app, Vec::new());
    }
}

/// A key's press and release with `modifiers`, as two frames' events.
pub fn key(key: Key, modifiers: Modifiers) -> [Vec<Event>; 2] {
    let event = |pressed| Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers,
    };
    [vec![event(true)], vec![event(false)]]
}

/// A primary click at `pos`, as three frames' events: move, press, release.
pub fn click(pos: egui::Pos2) -> [Vec<Event>; 3] {
    let button = |pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    [
        vec![Event::PointerMoved(pos)],
        vec![button(true)],
        vec![button(false)],
    ]
}

/// The point the `lock` step locks at, on `figure`: [`LOCK_AT`].
pub fn lock_point(figure: egui::Rect) -> egui::Pos2 {
    egui::pos2(
        figure.min.x + figure.width() * LOCK_AT.0,
        figure.max.y - figure.height() * LOCK_AT.1,
    )
}

/// The point the `click_node` step clicks on `layout`'s Stain page at `pixels_per_point`: the title of the colour
/// node's default place (02_stain.png's selected "colour · Event palette"), the drawer open and the canvas unmoved.
pub fn node_point(layout: &crate::layout::Layout, pixels_per_point: f32) -> egui::Pos2 {
    use crate::stain::canvas::{default_position, TITLE_H};
    let canvas = crate::stain::Regions::new(layout, pixels_per_point, false).canvas;
    let at = default_position(engine::contract::render_state::NodeKind::Map, 0);
    canvas.min + at.to_vec2() + egui::vec2(40.0, TITLE_H / 2.0)
}

/// The point the `remove_brightness` step clicks: on the title of the mock's brightness node at its default place, which
/// shares its column with the colour node, below it.
pub fn brightness_point(layout: &crate::layout::Layout, pixels_per_point: f32) -> egui::Pos2 {
    use crate::stain::canvas::{Canvas, TITLE_H};
    let canvas = crate::stain::Regions::new(layout, pixels_per_point, false).canvas;
    let g = crate::mock::stain::default_graph();
    let mut placed = Canvas::default();
    placed.place(&g);
    let at = g
        .nodes()
        .find(|n| {
            n.occupant
                == engine::contract::render_state::Occupant::Custom(
                    crate::mock::stain::LATE_FADE.into(),
                )
        })
        .and_then(|n| placed.positions.get(&n.id))
        .copied()
        .unwrap_or(canvas.min);
    canvas.min + at.to_vec2() + egui::vec2(40.0, TITLE_H / 2.0)
}

/// The point the `select_wire` step clicks: the middle of the wire from the mock's colour node to the combiner.
pub fn wire_point(layout: &crate::layout::Layout, pixels_per_point: f32) -> egui::Pos2 {
    use crate::stain::canvas::{wire, Canvas};
    let canvas = crate::stain::Regions::new(layout, pixels_per_point, false).canvas;
    let g = crate::mock::stain::default_graph();
    let mut placed = Canvas::default();
    placed.place(&g);
    let drawn = placed.drawn(&g, canvas.min);
    let find = |id| drawn.iter().find(|d| d.id == id);
    let colour = g
        .nodes()
        .find(|n| {
            n.occupant
                == engine::contract::render_state::Occupant::Named(
                    engine::contract::legend::outcome_palette().into(),
                )
        })
        .map(|n| n.id);
    let (Some(from), Some(to)) = (colour.and_then(find), find(crate::mock::stain::COMBINER)) else {
        return canvas.min;
    };
    let c = wire(from.out_port(1.0), to.in_port(0, 1.0), 1.0);
    ((c[0].to_vec2() + (c[1].to_vec2() + c[2].to_vec2()) * 3.0 + c[3].to_vec2()) / 8.0).to_pos2()
}

/// The point the `open_palette` step right-clicks: empty canvas below the nodes at the default pan and zoom.
pub fn palette_point(layout: &crate::layout::Layout, pixels_per_point: f32) -> egui::Pos2 {
    crate::stain::Regions::new(layout, pixels_per_point, false)
        .canvas
        .min
        + egui::vec2(330.0, 440.0)
}

/// A secondary click at `pos`, as three frames' events: move, press, release.
pub fn right_click(pos: egui::Pos2) -> [Vec<Event>; 3] {
    let button = |pressed| Event::PointerButton {
        pos,
        button: PointerButton::Secondary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    [
        vec![Event::PointerMoved(pos)],
        vec![button(true)],
        vec![button(false)],
    ]
}

/// The point a footer click lands on: the footer's left end, on its counts.
pub fn footer_point(footer: egui::Rect) -> egui::Pos2 {
    egui::pos2(footer.min.x + 40.0, footer.center().y)
}

/// A rendered screen: its pixels, RGBA8 row-major, and its names.
pub struct Shot {
    /// The size, in pixels.
    pub size: [u32; 2],
    /// The pixels.
    pub rgba: Vec<u8>,
    /// The accessible names with their rects.
    pub names: Vec<Name>,
}

/// Runs the app on the mock, its clock frozen, plays `steps` and renders the screen through `canvas`'s device: the
/// Explore screen, `01_main`.
pub fn shoot(canvas: std::sync::Arc<crate::mock::canvas::MockCanvas>, steps: &[Step]) -> Shot {
    shoot_screen(canvas, "01_main", steps)
}

/// [`shoot`] on `screen`: `02_stain` starts in Stain mode, any other screen in Explore.
pub fn shoot_screen(
    canvas: std::sync::Arc<crate::mock::canvas::MockCanvas>,
    screen: &str,
    steps: &[Step],
) -> Shot {
    shoot_case(canvas, screen, steps).0
}

/// [`shoot_screen`], with the compass's drawing as [`crate::explore::compass::record`] records it on `01_main`, after
/// the compass has come to rest ([`SETTLE_FRAMES`]); `None` on `02_stain`.
pub fn shoot_case(
    canvas: std::sync::Arc<crate::mock::canvas::MockCanvas>,
    screen: &str,
    steps: &[Step],
) -> (Shot, Option<serde_json::Value>) {
    use crate::app::App;
    use crate::layout::Layout;
    use crate::side::{EngineSide, MockSide};

    let side = MockSide::new(crate::mock::MockEngine::frozen(), Some(canvas.clone()));
    let mut app = App::new(side, FORMAT);
    if screen == "02_stain" {
        app.view.mode = engine::contract::view_ui::Mode::Stain;
    }
    let mut headless = Headless::new(SIZE, PIXELS_PER_POINT);
    let layout = Layout::new(headless.screen(), PIXELS_PER_POINT);
    let mut frames: Vec<Vec<Event>> = vec![Vec::new(), Vec::new()];
    for step in steps {
        for events in frames.drain(..) {
            let _ = headless.frame(&mut app, events);
        }
        match step {
            Step::RaiseWarning => app.side().engine().raise_warning(),
            Step::RaiseError => app.side().engine().raise_error(),
            other => play(&mut app, &mut headless, &layout, &mut frames, other)
                .expect("a step every engine side plays"),
        }
        frames.extend([Vec::new(), Vec::new()]);
    }
    for events in frames.drain(..) {
        let _ = headless.frame(&mut app, events);
    }
    for _ in 0..SETTLE_FRAMES {
        if !app.manifold.compass.moving {
            break;
        }
        let _ = headless.frame(&mut app, Vec::new());
    }
    let shot = render_frame(&canvas, &mut app, &mut headless);
    let compass = (screen != "02_stain").then(|| {
        use crate::explore::compass;
        let drawing = compass::current(layout.compass, &app.snapshot().sim, &app.manifold.compass);
        let mut record = compass::record(&drawing, compass::square(layout.compass));
        record["pixels_per_point"] = serde_json::json!(PIXELS_PER_POINT);
        record
    });
    (shot, compass)
}

/// The events of a `step` that edits the stain's structure, at the places its nodes are drawn.
pub fn structure(
    g: &engine::contract::render_state::StainGraph,
    layout: &crate::layout::Layout,
    step: &Step,
) -> Vec<Vec<Event>> {
    use crate::stain::canvas::{wire, Canvas, Drawn, TITLE_H};
    use engine::contract::render_state::NodeKind;
    let canvas = crate::stain::Regions::new(layout, PIXELS_PER_POINT, false).canvas;
    let mut placed = Canvas::default();
    placed.place(g);
    let nodes = placed.drawn(g, canvas.min);
    let of = |kind| nodes.iter().filter(move |d| d.kind == kind);
    let title = |d: &Drawn, x: f32| d.rect.min + egui::vec2(x, TITLE_H / 2.0);
    let mut maps = of(NodeKind::Map).map(|d| title(d, 40.0));
    match step {
        Step::SelectMaps => {
            let mut out: Vec<_> = maps.next().into_iter().flat_map(click).collect();
            let mut second: Vec<_> = maps.next().into_iter().flat_map(click).collect();
            for event in second.iter_mut().flatten() {
                if let Event::PointerButton { modifiers, .. } = event {
                    *modifiers = Modifiers::SHIFT;
                }
            }
            out.append(&mut second);
            out
        }
        Step::Comment => {
            let typed = vec![vec![], vec![], vec![Event::Text("What it becomes".into())]];
            let enter = key(Key::Enter, Modifiers::NONE);
            key(Key::C, Modifiers::NONE)
                .into_iter()
                .chain(typed)
                .chain(enter)
                .collect()
        }
        Step::Reroute => {
            let out = of(NodeKind::Out).next();
            let into = out.and_then(|d| Some((d, d.sources.first().copied().flatten()?)));
            let ends = into.and_then(|(to, id)| Some((nodes.iter().find(|d| d.id == id)?, to)));
            let Some((from, to)) = ends else {
                return Vec::new();
            };
            let c = wire(from.out_port(1.0), to.in_port(0, 1.0), 1.0).map(egui::Pos2::to_vec2);
            let middle = ((c[0] + (c[1] + c[2]) * 3.0 + c[3]) / 8.0).to_pos2();
            // The second click follows at once, or the two are too far apart to be a double-click.
            [&click(middle)[..], &click(middle)[1..]].concat()
        }
        Step::Collapse => {
            let toggle = of(NodeKind::Combiner).next().map(|d| title(d, 13.0));
            toggle.into_iter().flat_map(click).collect()
        }
        Step::CopyPaste => {
            let at = palette_point(layout, PIXELS_PER_POINT);
            let paste = vec![Event::Paste(String::new())];
            // Off what was pasted, so no tooltip covers it.
            let away = vec![Event::PointerMoved(at - egui::vec2(60.0, 0.0))];
            vec![
                vec![Event::Copy],
                vec![Event::PointerMoved(at)],
                paste,
                away,
            ]
        }
        _ => maps.next().into_iter().flat_map(right_click).collect(),
    }
}

/// One `step` on any engine side: the key and pointer events it sends are queued in `frames`, the frames after it,
/// and the edits it makes are made now. The warning and error steps raise one on the mock and are the mock's own
/// ([`shoot_case`]); here they are refused.
fn play<S: crate::side::EngineSide>(
    app: &mut crate::app::App<S>,
    headless: &mut Headless,
    layout: &crate::layout::Layout,
    frames: &mut Vec<Vec<Event>>,
    step: &Step,
) -> Result<(), String> {
    match step {
        Step::F3 => frames.extend(key(Key::F3, Modifiers::NONE)),
        // A capture makes no sound on the machine it runs on.
        Step::Listen => (app.trajectory.listen, app.listen.quiet) = (true, true),
        Step::ListenControls => app.listen.controls_first = true,
        Step::ListenReadout => app.listen.readout_first = true,
        Step::ListenVoices => {
            app.listen.readout_first = true;
            let panel = layout.trajectory;
            let at = panel.center_bottom() - egui::vec2(0.0, 0.2 * panel.height());
            frames.push(vec![Event::PointerMoved(at)]);
            frames.push(vec![Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, -230.0),
                phase: egui::TouchPhase::Move,
                modifiers: Modifiers::NONE,
            }]);
            // The scroll eases in over a few frames.
            frames.extend(std::iter::repeat_n(Vec::new(), 20));
        }
        Step::ListenKnown(known) => app.listen.known = Some(*known),
        Step::Tab => frames.extend(key(Key::Tab, Modifiers::NONE)),
        Step::ShiftTab => frames.extend(key(Key::Tab, Modifiers::SHIFT)),
        Step::Enter => frames.extend(key(Key::Enter, Modifiers::NONE)),
        Step::Escape => frames.extend(key(Key::Escape, Modifiers::NONE)),
        Step::ArrowUp => frames.extend(key(Key::ArrowUp, Modifiers::NONE)),
        Step::ArrowDown => frames.extend(key(Key::ArrowDown, Modifiers::NONE)),
        Step::ArrowLeft => frames.extend(key(Key::ArrowLeft, Modifiers::NONE)),
        Step::ArrowRight => frames.extend(key(Key::ArrowRight, Modifiers::NONE)),
        Step::Shortcuts => frames.extend(key(Key::Questionmark, Modifiers::SHIFT)),
        Step::ShiftArrowUp => frames.extend(key(Key::ArrowUp, Modifiers::SHIFT)),
        Step::ShiftArrowRight => frames.extend(key(Key::ArrowRight, Modifiers::SHIFT)),
        Step::Lock => {
            frames.push(vec![Event::PointerMoved(lock_point(layout.field))]);
            frames.extend(key(Key::K, Modifiers::NONE));
        }
        Step::ListenHold => return Err("capture: `listen_hold` is the real engine's".into()),
        Step::RaiseWarning | Step::RaiseError => {
            return Err(format!("capture: `{step:?}` raises on the mock only"));
        }
        Step::Hover => frames.push(vec![Event::PointerMoved(hover_point(layout.field))]),
        Step::Alt1 => frames.extend(key(Key::Num1, Modifiers::ALT)),
        Step::Space => frames.extend(key(Key::Space, Modifiers::NONE)),
        Step::Scrub(t) | Step::Scrubbing(t) => {
            app.set_field(crate::explore::time::playhead_edit(f64::from(*t)));
        }
        Step::ClickFooter => frames.extend(click(footer_point(layout.footer))),
        Step::ClickNode => frames.extend(click(node_point(layout, PIXELS_PER_POINT))),
        Step::Compass(case) => {
            for edit in case.edits(&app.snapshot().sim) {
                app.set_field(edit);
            }
            app.manifold.compass.mode = case.parameters().2;
        }
        Step::View(view) => app.stain.view = *view,
        Step::EditWgsl => app.stain.editing = app.stain.selected(),
        Step::RemoveBrightness => {
            frames.extend(click(brightness_point(layout, PIXELS_PER_POINT)));
            frames.extend(key(Key::Delete, Modifiers::NONE));
        }
        Step::SelectWire => frames.extend(click(wire_point(layout, PIXELS_PER_POINT))),
        Step::OpenPalette => frames.extend(right_click(palette_point(layout, PIXELS_PER_POINT))),
        Step::SelectMaps
        | Step::Comment
        | Step::Reroute
        | Step::Collapse
        | Step::CopyPaste
        | Step::NodeMenu => {
            let g = &app.snapshot().render.stain_graph;
            frames.extend(structure(g, layout, step));
        }
        Step::Run(case) => run_case(app, headless, *case),
        Step::Tier(tier) => app
            .windows
            .run
            .quality
            .select(crate::windows::quality::Mode::Tier(*tier)),
        Step::Inspector(case) => inspector_case(app, headless, [0.4, 0.6], *case),
        Step::StateMap => {
            let g = engine::contract::stain::preset::library()
                .map_err(|e| format!("capture: the presets: {e}"))?
                .into_iter()
                .find(|p| p.id == "state_map")
                .ok_or("capture: no State map preset")?
                .graph;
            app.set_field(engine::contract::set_field::SetField {
                edit: engine::contract::set_field::Edit::Render(
                    engine::contract::set_field::RenderField::StainGraph(g),
                ),
                no_history: false,
            });
            // A graph set by an edit is drawn only once it is compiled, which the app asks for only from the stain's
            // own controls; it compiles off the frame, so the frames run until it is drawn. Without either, the board
            // shows the stain it started with.
            app.side().recompile();
            let until = std::time::Instant::now() + std::time::Duration::from_secs(300);
            loop {
                let _ = headless.frame(app, Vec::new());
                if !app.side().compiling() || std::time::Instant::now() >= until {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        }
        Step::Export => {
            let ctx = headless.ctx.clone();
            app.open_window(&ctx, engine::contract::view_ui::Window::Export, None);
            let sidecar = crate::share::Sidecar::of(
                &app.snapshot().sim,
                &app.snapshot().render,
                app.view.f3_fill,
            );
            let export = &mut app.windows.export;
            export.path = std::env::temp_dir().join(EXPORT_FILE).display().to_string();
            if let Some(act) =
                crate::windows::export::activate(crate::windows::export::SAVE_PNG, export, &sidecar)
            {
                let _ = app.act_export(act);
            }
        }
        Step::Present => app.present = true,
        Step::RefineOff => app.windows.run.refine = false,
        Step::Unresolved | Step::QuadOverlayOff => {
            let now = app.snapshot().render.overlays.clone();
            let overlays = if *step == Step::Unresolved {
                engine::contract::render_state::Overlays {
                    unresolved: true,
                    ..now
                }
            } else {
                engine::contract::render_state::Overlays {
                    quad_lines: false,
                    texel_grid: false,
                    quad_labels: false,
                    queue_ranks: false,
                    cancelled_quads: false,
                    cache_state: false,
                    ..now
                }
            };
            app.set_field(engine::contract::set_field::SetField {
                edit: engine::contract::set_field::Edit::Render(
                    engine::contract::set_field::RenderField::Overlays(overlays),
                ),
                no_history: true,
            });
        }
        Step::Decoder => {
            use engine::contract::links;
            use engine::contract::set_field::{Edit, SetField, SimField};
            let mut l = app.snapshot().sim.links.clone();
            l.mass = links::at_defaults("stick_breaking");
            l.momenta = links::with_param(&l.momenta, "q_max", 3.0);
            app.set_field(SetField {
                edit: Edit::Sim(SimField::Links(l.clone())),
                no_history: false,
            });
            l.alpha = links::at_defaults("tanh_alpha");
            app.windows.decoder.staged = Some(l);
            app.view
                .windows
                .open
                .push(engine::contract::view_ui::Window::Decoder);
        }
    }
    Ok(())
}

/// The app on the real engine's `side`, its canvas `canvas`, rendered on `screen` (`02_stain` in Stain mode) after the
/// `steps`: the capture of the real app on the state `side` holds, the capture's view from the binary
/// (`crate::cli::real::open_capture`). The side follows the sim key, so each step's edit is computed on the CPU before
/// the next step and the shot shows the field the state asks for. The raise-warning and raise-error steps are the
/// mock's. Your shaders are `shaders`, read by the time it is rendered.
#[allow(clippy::too_many_arguments)]
pub fn shoot_real(
    mut side: crate::side::RealSide,
    canvas: &dyn Canvas,
    screen: &str,
    shaders: crate::shaders::Shaders,
    (quad_overlay, grid, lines): (bool, bool, crate::explore::lines::LinesState),
    check: Option<&crate::device::Check>,
    light: bool,
    quad_n: usize,
    steps: &[Step],
) -> Result<Shot, String> {
    side.hold_clock();
    let mut app = crate::app::App::new(side, FORMAT).with_shaders(shaders);
    app.windows.run.quality.set_n(quad_n);
    if let Some(check) = check {
        app = app.with_device_check(check);
    }
    app.lines = lines;
    if quad_overlay || grid {
        let overlays = engine::contract::render_state::Overlays {
            quad_lines: quad_overlay,
            texel_grid: quad_overlay,
            quad_labels: quad_overlay,
            queue_ranks: quad_overlay,
            cancelled_quads: quad_overlay,
            cache_state: quad_overlay,
            grid,
            ..Default::default()
        };
        app.set_field(engine::contract::set_field::SetField {
            edit: engine::contract::set_field::Edit::Render(
                engine::contract::set_field::RenderField::Overlays(overlays),
            ),
            no_history: true,
        });
    }
    if screen == "02_stain" {
        app.view.mode = engine::contract::view_ui::Mode::Stain;
    }
    let mut headless = Headless::new(SIZE, PIXELS_PER_POINT);
    if light {
        headless.ctx.set_theme(egui::Theme::Light);
    }
    // A tier is a setting the shot is taken under, not a step taken on a finished field: picked before the first
    // settle, so the field is computed once, at that tier's `E`.
    for step in steps {
        match step {
            Step::Tier(tier) => app
                .windows
                .run
                .quality
                .select(crate::windows::quality::Mode::Tier(*tier)),
            Step::RefineOff => app.windows.run.refine = false,
            _ => {}
        }
    }
    for _ in 0..2 {
        let _ = headless.frame(&mut app, Vec::new());
        app.shaders.wait();
    }
    settle_field(&mut app, &mut headless)?;
    // The real side's steps: the cursor on the figure, and every step the mock plays too. An edit's field is computed
    // before the next step, so the shot is of the picture the edit asks for.
    let layout = Layout::new(headless.screen(), PIXELS_PER_POINT);
    let mut frames: Vec<Vec<Event>> = Vec::new();
    for step in steps {
        for events in frames.drain(..) {
            let _ = headless.frame(&mut app, events);
        }
        // Painted, as the window paints every frame and a headless frame does not: a stain that compares playheads
        // compares the ones drawn.
        if matches!(step, Step::Scrub(_)) {
            let _ = render_frame_on(canvas, &mut app, &mut headless);
        }
        match step {
            Step::Hover => {
                // The frames run until the worker has marched the pixel to its end, so the shot is of the whole
                // path.
                let at = hover_point(layout.figure);
                let _ = headless.frame(&mut app, vec![Event::PointerMoved(at)]);
                let mut waited = 0;
                while !app
                    .side()
                    .hover_path()
                    .is_some_and(|p| p.complete && !p.points.is_empty())
                {
                    std::thread::sleep(std::time::Duration::from_millis(20));
                    let _ = headless.frame(&mut app, Vec::new());
                    waited += 1;
                    assert!(waited < 3000, "the hover trace never completed");
                }
            }
            Step::ListenHold => {
                (app.trajectory.listen, app.listen.quiet) = (true, true);
                let begun = crate::clock::time::Instant::now();
                // Along the figure's middle, where the bounded runs lie among the rest.
                let went_on = (0..60).any(|k| {
                    let x = layout.figure.width() * (0.3 + 0.005 * k as f32);
                    let at =
                        layout.figure.left_center() + egui::vec2(x, -0.06 * layout.figure.height());
                    app.listen.heard = None;
                    // Past the cursor's rest, the listen dwell and the run itself.
                    for _ in 0..60 {
                        let _ = headless.frame(&mut app, vec![Event::PointerMoved(at)]);
                        std::thread::sleep(std::time::Duration::from_millis(20));
                    }
                    let heard = app.listen.heard.as_ref();
                    heard.is_some_and(|h| h.onward() && h.bounded())
                        || begun.elapsed().as_secs() > 120
                });
                if !went_on || begun.elapsed().as_secs() > 120 {
                    return Err("capture: no run under the cursor went on".into());
                }
            }
            other => {
                play(&mut app, &mut headless, &layout, &mut frames, other)?;
                // The inspector's pane settles over a few frames before the next step's edit.
                if matches!(other, Step::Inspector(_)) {
                    for _ in 0..6 {
                        let _ = headless.frame(&mut app, Vec::new());
                    }
                }
            }
        }
        frames.extend([Vec::new(), Vec::new()]);
        for events in frames.drain(..) {
            let _ = headless.frame(&mut app, events);
        }
        if let Step::Scrubbing(_) = step {
            // Shot mid-scrub: the frames run until Time reads the re-integration's progress, and no further. A scrub
            // that never shows one has nothing for this shot to show: refused, not shot.
            let mut frames_run = 0;
            while app.side().refining().is_none() {
                if frames_run == SCRUBBING_FRAMES {
                    return Err(format!(
                        "capture: `{step:?}` read no progress in {SCRUBBING_FRAMES} frames; nothing was written"
                    ));
                }
                let _ = headless.frame(&mut app, Vec::new());
                frames_run += 1;
            }
        } else {
            settle_field(&mut app, &mut headless)?;
        }
    }
    if steps.contains(&Step::Listen) {
        let begun = crate::clock::time::Instant::now();
        loop {
            let _ = headless.frame(&mut app, Vec::new());
            if !app.listen.busy() || begun.elapsed().as_secs() > 180 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let _ = headless.frame(&mut app, Vec::new());
    }
    if screen == "10_measure" {
        measure_region(&mut app, &mut headless);
    }
    // The Chart builder's quick render marches on its own thread: the shot waits for it, so the strip is drawn.
    let begun = crate::clock::time::Instant::now();
    while app.windows.chart.quick.pending() && begun.elapsed().as_secs() < 300 {
        std::thread::sleep(std::time::Duration::from_millis(50));
        let _ = headless.frame(&mut app, Vec::new());
    }
    let shot = final_shot(canvas, &mut app, &mut headless);
    // A shot mid-scrub is of the re-integration under way: unsettled by design.
    if !matches!(steps.last(), Some(Step::Scrubbing(_))) {
        finished(app.side().refinement())?;
    }
    Ok(shot)
}

/// The shot of `app` as it stands, through `canvas`'s device. A headless frame paints nothing, and the Legend is of
/// the picture last painted: one frame is painted first, so the shot's snapshot carries the keys of what it shows.
pub fn final_shot<S: crate::side::EngineSide>(
    canvas: &dyn Canvas,
    app: &mut crate::app::App<S>,
    headless: &mut Headless,
) -> Shot {
    let _ = render_frame_on(canvas, app, headless);
    render_frame_on(canvas, app, headless)
}

/// Frames until the view shows its finished field ([`Refinement::settled`]): every quad held, no job running and no
/// finer level due. Refuses where it never does ([`finished`]), so a capture is never of a half-computed field.
fn settle_field(
    app: &mut crate::app::App<crate::side::RealSide>,
    headless: &mut Headless,
) -> Result<(), String> {
    let begun = crate::clock::time::Instant::now();
    let mut said = None;
    loop {
        let _ = headless.frame(app, Vec::new());
        let status = app.side().refinement();
        let computing = app.side().computing() || app.lines.busy();
        // Nothing asked for and nothing running (a side that follows nothing, or one held under the device prompt):
        // there is nothing to wait on, as `finished` reads a missing status.
        if nothing_to_wait_on(status, computing) {
            return Ok(());
        }
        if let Some(r) = status.filter(|r| said != Some((r.level, r.held))) {
            said = Some((r.level, r.held));
            eprintln!(
                "capture: {:.1} s · level {} (screen {}) · {}/{} quads held · {:.2} px/texel",
                begun.elapsed().as_secs_f64(),
                r.level,
                r.screen_level,
                r.held,
                r.quads,
                r.texel_px
            );
        }
        if status.is_some_and(|r| r.settled()) && !computing {
            return Ok(());
        }
        if status.is_some_and(|r| r.halted || r.failed > 0) {
            return finished(status);
        }
        if begun.elapsed().as_secs() > FIELD_WAIT_SECONDS {
            return finished(status).and(Err(format!(
                "capture: the field was not computed in {FIELD_WAIT_SECONDS} s"
            )));
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// Whether the settle loop has nothing to wait on: no quad was asked for and no job runs.
pub fn nothing_to_wait_on(status: Option<Refinement>, computing: bool) -> bool {
    status.is_none() && !computing
}

/// Whether a capture may be written: the view's refinement is `status` and it is settled. The message says what is
/// missing. A capture with no quads asked for (a side that follows nothing) has nothing to wait on and passes.
pub fn finished(status: Option<Refinement>) -> Result<(), String> {
    match status.and_then(|r| r.unfinished()) {
        None => Ok(()),
        Some(why) => Err(format!(
            "capture: refused, the field is not finished ({why}); nothing was written"
        )),
    }
}

/// The most a capture waits for one field.
const FIELD_WAIT_SECONDS: u64 = 3600;

/// The frames a mid-scrub shot waits at most for Time to read the scrub's progress.
const SCRUBBING_FRAMES: usize = 600;

/// The Measure screen: the window open, a square dragged over the middle of the figure, the count run to its end.
fn measure_region(app: &mut crate::app::App<crate::side::RealSide>, headless: &mut Headless) {
    let ctx = headless.ctx.clone();
    app.open_window(&ctx, engine::contract::view_ui::Window::Measure, None);
    app.dimension.levels = 4;
    let _ = headless.frame(app, Vec::new());
    let field = crate::layout::Layout::new(headless.screen(), PIXELS_PER_POINT).field;
    let side = field.width().min(field.height()) * 0.4;
    let from = field.center() - egui::vec2(side, side) / 2.0;
    let to = from + egui::vec2(side, side);
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let _ = headless.frame(app, vec![egui::Event::PointerMoved(from)]);
    let _ = headless.frame(app, vec![button(from, true)]);
    for k in 1..=4 {
        let at = from + (to - from) * (k as f32 / 4.0);
        let _ = headless.frame(app, vec![egui::Event::PointerMoved(at)]);
    }
    let _ = headless.frame(app, vec![button(to, false)]);
    while app.dimension.running() {
        let _ = headless.frame(app, Vec::new());
    }
    let _ = headless.frame(app, Vec::new());
}

/// Runs one more frame of `app` on `headless` (at [`SIZE`] and [`PIXELS_PER_POINT`]) with no input and renders it
/// through `canvas`'s device: the capture of the app as it stands.
pub fn render_frame(
    canvas: &crate::mock::canvas::MockCanvas,
    app: &mut crate::app::App<crate::side::MockSide>,
    headless: &mut Headless,
) -> Shot {
    render_frame_on(canvas, app, headless)
}

/// [`render_frame`] on any engine side, through `canvas`'s device.
pub fn render_frame_on<S: crate::side::EngineSide>(
    canvas: &dyn Canvas,
    app: &mut crate::app::App<S>,
    headless: &mut Headless,
) -> Shot {
    let output = headless.frame(app, Vec::new());
    let names = headless.names(&output);
    let primitives = headless.ctx.tessellate(output.shapes, PIXELS_PER_POINT);
    let clear = crate::app::clear_colour(&headless.ctx.global_style().visuals);
    let rgba = render(canvas, &headless.textures, &primitives, clear);
    Shot {
        size: SIZE,
        rgba,
        names,
    }
}

/// Renders `primitives` offscreen on `canvas`'s device at [`SIZE`] and reads the pixels back, the target first
/// cleared to `clear`.
pub(crate) fn render(
    canvas: &dyn Canvas,
    textures: &egui::TexturesDelta,
    primitives: &[egui::ClippedPrimitive],
    clear: egui::Color32,
) -> Vec<u8> {
    render_at(canvas, textures, primitives, clear, SIZE)
}

/// [`render`] at `size`, in pixels.
pub(crate) fn render_at(
    canvas: &dyn Canvas,
    textures: &egui::TexturesDelta,
    primitives: &[egui::ClippedPrimitive],
    clear: egui::Color32,
    size: [u32; 2],
) -> Vec<u8> {
    let context = canvas.context();
    let (device, queue) = (&context.device, &context.queue);
    let [w, h] = size;
    let mut renderer = egui_wgpu::Renderer::new(device, FORMAT, Default::default());
    for (id, deltas) in &textures.set {
        for delta in deltas {
            renderer.update_texture(device, queue, *id, delta);
        }
    }
    let screen = egui_wgpu::ScreenDescriptor {
        size_in_pixels: size,
        pixels_per_point: PIXELS_PER_POINT,
    };
    let extent = wgpu::Extent3d {
        width: w,
        height: h,
        depth_or_array_layers: 1,
    };
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("capture"),
        size: extent,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT.union(wgpu::TextureUsages::COPY_SRC),
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let row = (w * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("capture readback"),
        size: u64::from(row) * u64::from(h),
        usage: wgpu::BufferUsages::MAP_READ.union(wgpu::BufferUsages::COPY_DST),
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    let mut commands = renderer.update_buffers(device, queue, &mut encoder, primitives, &screen);
    let [r, g, b, a] = clear.to_normalized_gamma_f32().map(f64::from);
    {
        let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        renderer.render(&mut pass.forget_lifetime(), primitives, &screen);
    }
    encoder.copy_texture_to_buffer(
        target.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: Some(h),
            },
        },
        extent,
    );
    commands.push(encoder.finish());
    queue.submit(commands);
    let slice = readback.slice(..);
    slice.map_async(wgpu::MapMode::Read, |r| {
        r.expect("capture readback map failed")
    });
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("device poll failed");
    let mapped = slice.get_mapped_range().expect("capture readback range");
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h as usize {
        let start = y * row as usize;
        rgba.extend_from_slice(&mapped[start..start + (w * 4) as usize]);
    }
    drop(mapped);
    readback.unmap();
    rgba
}

/// The file the compass's drawing is written to, beside [`CAPTURE`] (R-451 B8).
pub const COMPASS: &str = "compass.json";

/// Writes the compass's drawing `compass`, as [`shoot_case`] records it, into `out`'s [`COMPASS`].
pub fn write_compass(compass: &serde_json::Value, out: &Path) -> Result<(), String> {
    fs::create_dir_all(out).map_err(|e| format!("cannot create {}: {e}", out.display()))?;
    let path = out.join(COMPASS);
    fs::write(&path, compass.to_string())
        .map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// Writes `shot` into `out`: [`CAPTURE`] and [`NAMES`].
pub fn write(shot: &Shot, out: &Path) -> Result<(), String> {
    fs::create_dir_all(out).map_err(|e| format!("cannot create {}: {e}", out.display()))?;
    let path = out.join(CAPTURE);
    let file =
        fs::File::create(&path).map_err(|e| format!("cannot create {}: {e}", path.display()))?;
    let [w, h] = shot.size;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
    encoder
        .write_header()
        .and_then(|mut writer| writer.write_image_data(&shot.rgba))
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let names: Vec<serde_json::Value> = shot
        .names
        .iter()
        .map(|n| serde_json::json!({ "name": n.name, "rect": n.rect }))
        .collect();
    let text = serde_json::json!({ "size": shot.size, "names": names }).to_string();
    let path = out.join(NAMES);
    fs::write(&path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// The capture command's arguments, after `capture`: `--screen <screen> --steps <steps> --out <dir>`, and
/// `--shaders <dir>`, and on the real engine `--quad <N>`, `--theme light|dark`, `--grid`, `--lines`, `--axes`,
/// `--preset <id>`, `--symmetry on|off`, `--chart <json>` and `--links <json>`.
#[derive(Debug, PartialEq)]
pub struct Args {
    /// The screen.
    pub screen: String,
    /// The steps.
    pub steps: Vec<Step>,
    /// The output directory.
    pub out: std::path::PathBuf,
    /// The folder of shaders the app reads, never the person's own unless named; none reads none.
    pub shaders: Option<std::path::PathBuf>,
    /// The real engine's quad resolution `N` to shoot with its debug overlay on; none shoots the opening quad.
    pub quad: Option<usize>,
    /// The real engine's screenshot with the chart grid on (`--grid on`).
    pub grid: bool,
    /// The line system's state for the real engine's screenshot: the contour sets (`--lines`) and the axes (`--axes`).
    pub lines: (Option<String>, Option<String>),
    /// The symmetry filter on or off (`--symmetry on|off`): each symmetry pair shown once; none takes the chart's
    /// default.
    pub symmetry: Option<bool>,
    /// The real engine's screenshot in the light theme (`--theme light`), for the screenshots; the app is dark.
    pub light: bool,
    /// The outcome preset the real engine's screenshot is taken on (`--preset <id>`), picked as the chart picker picks
    /// it; none shoots the capture's view.
    pub preset: Option<engine::outcome_presets::Preset>,
    /// The edits the real engine's key takes after the preset, in order: `--chart <json>` (the chart group, so a tilt or
    /// a mapping) and `--links <json>`.
    pub edits: Vec<engine::contract::set_field::SimField>,
    /// The stain the real engine's screenshot is drawn with (`--stain <id>`); none draws the capture's.
    pub stain: Option<String>,
    /// The horizon `T` the real engine's field is marched to (`--horizon <T>`), as written: each sample's state is its
    /// state at `T` or at its end; none keeps the capture's own.
    pub horizon: Option<String>,
    /// The chart preset the real engine's screenshot is taken on (`--plane <id>`), put on as the chart switcher puts it.
    pub plane: Option<engine::chart_presets::ChartPreset>,
    /// The masses of a third-body chart's screenshot (`--masses a:b:c`), a ratio of positive whole numbers.
    pub masses: Option<[u32; 3]>,
    /// Stain params to set before the shot (`--set name=value,…`, a vector's components joined by `:`): each on every
    /// node of the stain that declares it. Each value as written, checked to be numbers.
    pub set: Vec<(String, String)>,
}

/// `--set`'s `name=value,…`, a vector's components joined by `:`.
fn parse_set(text: &str) -> Result<Vec<(String, String)>, String> {
    text.split(',')
        .map(|item| {
            let (name, value) = item
                .split_once('=')
                .ok_or(format!("capture: --set takes name=value, not `{item}`"))?;
            set_values(name, value)?;
            Ok((name.to_owned(), value.to_owned()))
        })
        .collect()
}

/// A `--set` value's numbers.
pub fn set_values(name: &str, value: &str) -> Result<Vec<f64>, String> {
    value
        .split(':')
        .map(|v| {
            v.parse::<f64>()
                .map_err(|_| format!("capture: --set {name}: `{v}` is not a number"))
        })
        .collect()
}

impl Args {
    /// Parses `args`; `--steps` may be empty or left out, and each flag is given once.
    pub fn parse(args: &[String]) -> Result<Self, String> {
        let (mut screen, mut steps, mut out, mut shaders, mut quad, mut theme, mut grid) =
            (None, None, None, None, None, None, None);
        let (mut lines, mut axes, mut preset, mut symmetry) = (None, None, None, None);
        let (mut chart, mut links) = (None, None);
        let (mut stain, mut horizon, mut plane, mut masses, mut set) =
            (None, None, None, None, None);
        let mut it = args.iter();
        while let Some(flag) = it.next() {
            let slot = match flag.as_str() {
                "--screen" => &mut screen,
                "--steps" => &mut steps,
                "--out" => &mut out,
                "--shaders" => &mut shaders,
                "--quad" => &mut quad,
                "--theme" => &mut theme,
                "--grid" => &mut grid,
                "--lines" => &mut lines,
                "--axes" => &mut axes,
                "--preset" => &mut preset,
                "--symmetry" => &mut symmetry,
                "--chart" => &mut chart,
                "--links" => &mut links,
                "--stain" => &mut stain,
                "--horizon" => &mut horizon,
                "--plane" => &mut plane,
                "--masses" => &mut masses,
                "--set" => &mut set,
                other => return Err(format!("capture: unknown argument `{other}`")),
            };
            let value = it
                .next()
                .ok_or_else(|| format!("capture: {flag} needs a value"))?;
            if slot.replace(value.clone()).is_some() {
                return Err(format!("capture: {flag} given twice"));
            }
        }
        let screen = screen.ok_or("capture: --screen is required")?;
        if !SCREENS.contains(&screen.as_str()) {
            return Err(format!(
                "capture: no screen `{screen}`; the screens are {}",
                SCREENS.join(", ")
            ));
        }
        Ok(Self {
            screen,
            steps: Step::parse_list(steps.as_deref().unwrap_or(""))?,
            out: out.ok_or("capture: --out is required")?.into(),
            shaders: shaders.map(Into::into),
            grid: match grid.as_deref() {
                None | Some("off") => false,
                Some("on") => true,
                Some(other) => return Err(format!("capture: --grid is on or off, not `{other}`")),
            },
            lines: (lines, axes),
            set: set.as_deref().map_or(Ok(Vec::new()), parse_set)?,
            stain,
            horizon: match horizon {
                Some(t) if t.parse::<f64>().is_ok_and(|t| t.is_finite() && t > 0.0) => Some(t),
                Some(t) => return Err(format!("capture: --horizon is a time T > 0, not `{t}`")),
                None => None,
            },
            symmetry: match symmetry.as_deref() {
                None => None,
                Some("off") => Some(false),
                Some("on") => Some(true),
                Some(other) => {
                    return Err(format!("capture: --symmetry is on or off, not `{other}`"))
                }
            },
            plane: plane
                .map(|id| {
                    engine::chart_presets::ChartPreset::ALL
                        .into_iter()
                        .find(|p| p.id() == id)
                        .ok_or(format!(
                            "capture: --plane is one of {:?}",
                            engine::chart_presets::ChartPreset::ALL.map(|p| p.id())
                        ))
                })
                .transpose()?,
            masses: masses
                .map(|m| {
                    let parts: Result<Vec<u32>, _> = m.split(':').map(str::parse).collect();
                    match parts.as_deref() {
                        Ok(&[a, b, c]) if a > 0 && b > 0 && c > 0 => Ok([a, b, c]),
                        _ => Err(format!(
                            "capture: --masses is three positive whole numbers a:b:c, not `{m}`"
                        )),
                    }
                })
                .transpose()?,
            preset: preset
                .map(|id| {
                    engine::outcome_presets::Preset::ALL
                        .into_iter()
                        .find(|p| p.id() == id)
                        .ok_or(format!(
                            "capture: --preset is one of {:?}",
                            engine::outcome_presets::Preset::ALL.map(|p| p.id())
                        ))
                })
                .transpose()?,
            edits: {
                use engine::contract::set_field::SimField;
                let json = |flag: &str, text: &str| format!("capture: --{flag}: {text}");
                let mut edits = Vec::new();
                if let Some(text) = chart {
                    let value =
                        serde_json::from_str(&text).map_err(|e| json("chart", &e.to_string()))?;
                    edits.push(SimField::Chart(value));
                }
                if let Some(text) = links {
                    let value =
                        serde_json::from_str(&text).map_err(|e| json("links", &e.to_string()))?;
                    edits.push(SimField::Links(value));
                }
                edits
            },
            light: match theme.as_deref() {
                None | Some("dark") => false,
                Some("light") => true,
                Some(other) => {
                    return Err(format!("capture: --theme is light or dark, not `{other}`"))
                }
            },
            quad: quad
                .map(|n| {
                    n.parse::<usize>()
                        .ok()
                        .filter(|n| crate::real::QUAD_RESOLUTIONS.contains(n))
                        .ok_or(format!(
                            "capture: --quad is one of {:?}",
                            crate::real::QUAD_RESOLUTIONS
                        ))
                })
                .transpose()?,
        })
    }
}
