//! Display, the last stages (render_gui_spec §G5 "Display — the last stages"; 04_windows.png): the fixed order
//! SimState → stain → Print graph → display scale → gamut clamp → colour-vision simulation → screen, shown as a chain;
//! the Print toggle in the style's old place (the Print panel's slots are a later window), the display scale, the gamut
//! clamp, the colour-vision simulation (off, deuteranopia, protanopia, tritanopia, achromatopsia) and the one display
//! overlay, the cursor crosshair. Grid, class edges and `t_end` contours are Lines ▾ presets and Overlays ▾'s.
//!
//! Every choice here is the GUI's own, the viewer's setting: none is a `SetField`.

use eframe::egui::{Button, Checkbox, Label, TextWrapMode, Ui};

use crate::keyboard::scopes::{Scope, ScopeId, ScopeTree};
use crate::windows::{section, Keys};

/// The window's scope.
pub const WINDOW: ScopeId = "win_display";
/// Its title.
pub const TITLE: &str = "Display";

/// The fixed order, stage by stage.
pub const ORDER: [&str; 7] = [
    "SimState",
    "stain",
    "Print graph",
    "display scale",
    "gamut clamp",
    "colour-vision simulation",
    "screen",
];

/// The Print section.
pub const PRINT: ScopeId = "dp_print";
/// The colour-vision simulation's section.
pub const CVD: ScopeId = "dp_cvd";
/// The display scale's section.
pub const SCALE: ScopeId = "dp_scale";
/// The gamut clamp's section.
pub const GAMUT: ScopeId = "dp_gamut";
/// The overlays' section.
pub const OVERLAYS: ScopeId = "dp_overlays";

/// Plain (the identity) and Print, in order.
pub const PRINT_MODES: [(ScopeId, &str); 2] = [("dp_plain", "Plain"), ("dp_print_on", "Print")];
/// The Print buttons' hover tip.
pub const PRINT_TIP: &str = "Figure only; checks run with Plain";

/// The render→display scales, in order: the render's pixels per screen pixel.
/// The plan is unclear here; chose fit, 1× and 2× because the spec names the stage but no values.
pub const SCALES: [(ScopeId, &str); 3] = [
    ("dp_scale_fit", "fit"),
    ("dp_scale_1x", "1×"),
    ("dp_scale_2x", "2×"),
];
/// The gamut clamp's switch.
pub const CLAMP: ScopeId = "dp_gamut_clamp";
/// The gamut clamp's hover tip.
pub const CLAMP_TIP: &str = "Clip out-of-gamut colours";

/// The colour-vision simulations, in order.
pub const SIMULATIONS: [(ScopeId, &str); 5] = [
    ("dp_cvd_off", "off"),
    ("dp_deuteranopia", "deuteranopia"),
    ("dp_protanopia", "protanopia"),
    ("dp_tritanopia", "tritanopia"),
    ("dp_achromatopsia", "achromatopsia"),
];
/// The cursor crosshair's switch.
pub const CROSSHAIR: ScopeId = "dp_crosshair";

/// Display's own choices.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct State {
    /// Print rather than Plain: Plain by default.
    pub print: bool,
    /// The display scale, by its index in [`SCALES`]: fit by default.
    pub scale: usize,
    /// The gamut clamp: on by default.
    pub gamut_clamp: bool,
    /// The colour-vision simulation, by its index in [`SIMULATIONS`]: off by default.
    pub simulation: usize,
    /// The cursor crosshair.
    pub crosshair: bool,
}

impl Default for State {
    fn default() -> Self {
        Self {
            print: false,
            scale: 0,
            gamut_clamp: true,
            simulation: 0,
            crosshair: false,
        }
    }
}

/// Joins the window's sections and elements to `tree`, in order.
pub fn register(tree: &mut ScopeTree) {
    tree.register(Some(WINDOW), Scope::group(PRINT, "Print"));
    for (id, label) in PRINT_MODES {
        tree.register(Some(PRINT), Scope::control(id, label));
    }
    tree.register(Some(WINDOW), Scope::group(SCALE, "Display scale"));
    for (id, label) in SCALES {
        tree.register(Some(SCALE), Scope::control(id, label));
    }
    tree.register(Some(WINDOW), Scope::group(GAMUT, "Gamut clamp"));
    tree.register(Some(GAMUT), Scope::control(CLAMP, "clamp"));
    tree.register(Some(WINDOW), Scope::group(CVD, "Colour-vision simulation"));
    for (id, label) in SIMULATIONS {
        tree.register(Some(CVD), Scope::control(id, label));
    }
    tree.register(Some(WINDOW), Scope::group(OVERLAYS, "Overlays"));
    tree.register(
        Some(OVERLAYS),
        Scope::control(CROSSHAIR, "cursor crosshair"),
    );
}

/// Enter on control `id`, as its click: a mode, a scale or a simulation is chosen, a switch toggles.
pub fn activate(id: &str, state: &mut State) {
    if let Some(i) = PRINT_MODES.iter().position(|(s, _)| *s == id) {
        state.print = i == 1;
    } else if let Some(i) = SCALES.iter().position(|(s, _)| *s == id) {
        state.scale = i;
    } else if let Some(i) = SIMULATIONS.iter().position(|(s, _)| *s == id) {
        state.simulation = i;
    } else if id == CLAMP {
        state.gamut_clamp = !state.gamut_clamp;
    } else if id == CROSSHAIR {
        state.crosshair = !state.crosshair;
    }
}

/// Draws one row of exclusive choices, pushing the clicked id.
fn choices(
    ui: &mut Ui,
    keys: &mut Keys<'_>,
    items: &[(ScopeId, &str)],
    chosen: usize,
    tip: Option<&str>,
    clicked: &mut Vec<ScopeId>,
) {
    ui.horizontal_wrapped(|ui| {
        for (i, (id, label)) in items.iter().enumerate() {
            let mut button = ui.add(Button::selectable(chosen == i, *label));
            if let Some(tip) = tip {
                button = button.on_hover_text(tip);
            }
            if button.clicked() {
                clicked.push(*id);
            }
            keys.place(id, &button);
        }
    });
}

/// Draws the window's content, its clicks acting as Enter does.
pub fn show(ui: &mut Ui, keys: &mut Keys<'_>, state: &mut State) {
    ui.horizontal_wrapped(|ui| {
        for (i, stage) in ORDER.iter().enumerate() {
            if i > 0 {
                ui.label("→");
            }
            // Extend: a stage never wraps inside itself, only between stages.
            ui.add(Label::new(*stage).wrap_mode(TextWrapMode::Extend));
        }
    });
    ui.add_space(8.0);
    let mut clicked = Vec::new();
    section(ui, keys, PRINT, "Print", |ui, keys| {
        choices(
            ui,
            keys,
            &PRINT_MODES,
            usize::from(state.print),
            Some(PRINT_TIP),
            &mut clicked,
        );
    });
    section(ui, keys, SCALE, "Display scale", |ui, keys| {
        choices(ui, keys, &SCALES, state.scale, None, &mut clicked);
    });
    section(ui, keys, GAMUT, "Gamut clamp", |ui, keys| {
        let mut on = state.gamut_clamp;
        let check = ui
            .add(Checkbox::new(&mut on, "clamp"))
            .on_hover_text(CLAMP_TIP);
        if check.clicked() {
            clicked.push(CLAMP);
        }
        keys.place(CLAMP, &check);
    });
    section(ui, keys, CVD, "Colour-vision simulation", |ui, keys| {
        choices(ui, keys, &SIMULATIONS, state.simulation, None, &mut clicked);
    });
    section(ui, keys, OVERLAYS, "Overlays", |ui, keys| {
        let mut on = state.crosshair;
        let check = ui.add(Checkbox::new(&mut on, "cursor crosshair"));
        if check.clicked() {
            clicked.push(CROSSHAIR);
        }
        keys.place(CROSSHAIR, &check);
    });
    for id in clicked {
        activate(id, state);
    }
}
