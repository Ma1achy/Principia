//! Run, from the top bar (render_gui_spec §G5 "Run — from the top bar", §G13; 04_windows.png): the
//! parameters the contracts define, under their contract names, with no "tolerance" field and no persistence count.
//! Integration: integrator_contract Part 3's `T_horizon`, the landing grid `Δ_sync` (docs/design/principia_one_march.md,
//! "One clock"), `N_max`, `r_sub` / `gamma_sub`, `r_coll`, `r_close`, `eps_E` / `eps_L` and the occupant as two selectors
//! (regularisation × stepper); Escape: the escape rule, whether the first label stops the march, `tau` and the
//! escape window; Refinement: the split threshold `tau`, the quality selector (Auto, the named tiers, Custom,
//! [`super::quality`]), the frame budget, max depth, ensemble `E`, the Custom fields and the target-utilisation ceiling;
//! Recompute and Cancel, with progress.
//!
//! Every value starts at its contract default, read from `SimUniforms::default()` (Part 3's table), never retyped.
//! `T_horizon` and `Δ_sync` are `SimConfig`'s `Horizon { t, delta_sync }` (gui_state_contract §2): `T` seeded from the
//! snapshot when the window opens and sent as one undoable `SetField`, `SimField::Horizon`, on Recompute, on a typed
//! value, and every frame a drag moves it; `Δ_sync` shown as the snapshot holds it and sent the same way on a typed
//! value the engine would march. The split threshold is `SimConfig`'s `quality.tau`, mirrored from the snapshot and sent
//! as one undoable `SimField::Quality` on a typed value; `r_coll` is `SimConfig`'s `collision.r_coll`, the same way as a
//! `SimField::Collision`. The other fields are a GUI-local `SimUniforms` draft until the
//! real engine reads them.
//!
//! This module builds the quality selector, its named tiers and the Custom fields on the mock; the real engine's
//! tier (`SimConfig.quality`, the arbiter's writes, its overlay) connects to this selector and adds no second one.

use eframe::egui::{Button, Checkbox, ProgressBar, RichText, Slider, SliderClamping, TextEdit, Ui};

use engine::contract::set_field::{Edit, SetField, SimField};
use engine::contract::sim_config::{Checkerboard, Collision, Escape, Horizon};
use engine::contract::sim_uniforms::SimUniforms;
use engine::dispatch::validate::{
    check_delta_sync, check_none_grid, check_r_coll, DispatchError, DELTA_SYNC_CEILING,
    DELTA_SYNC_FLOOR,
};
use engine::field::ensemble::Tier;

use super::quality::{takes_addons, Addon, Knob, Mode, Quality};
use crate::keyboard::scopes::{Adjust, Base, Scope, ScopeId, ScopeTree, StepKind};
use crate::windows::{section, Keys, FORM_LABEL_W};

/// The window's scope.
pub const WINDOW: ScopeId = "win_run";
/// Its title, as 04_windows.png's.
pub const TITLE: &str = "Run";

/// The Integration section.
pub const INTEGRATION: ScopeId = "run_integration";
/// The Escape section.
pub const ESCAPE: ScopeId = "run_escape";
/// The Refinement section.
pub const REFINEMENT: ScopeId = "run_refinement";
/// The Quad section: the texel resolution of the one quad.
pub const QUAD: ScopeId = "run_quad";
/// Recompute and Cancel.
pub const ACTIONS: ScopeId = "run_actions";

/// `T_horizon`, on its slider.
pub const T_HORIZON: ScopeId = "run_t_horizon";
/// `T_horizon`, typed.
pub const T_TEXT: ScopeId = "run_t_text";
/// The regularisation Heggie.
pub const HEGGIE: ScopeId = "run_heggie";
/// The regularisation Aarseth–Zare.
pub const AARSETH: ScopeId = "run_aarseth";
/// `Δ_sync`, typed.
pub const DELTA_SYNC: ScopeId = "run_delta_sync";
/// The escape option: the first label stops the march and stays.
pub const STOP_ON_ESCAPE: ScopeId = "run_stop_on_escape";
/// Quality: Auto.
pub const QUALITY_AUTO: ScopeId = "run_quality_auto";
/// Quality: High.
pub const QUALITY_HIGH: ScopeId = "run_quality_high";
/// Quality: Custom.
pub const QUALITY_CUSTOM: ScopeId = "run_quality_custom";
/// The Custom field FTLE.
pub const FTLE: ScopeId = "run_ftle";
/// The Potato and Low add-on spread copy.
pub const SPREAD_COPY: ScopeId = "run_spread_copy";
/// The Potato and Low add-on FTLE.
pub const FTLE_ADDON: ScopeId = "run_ftle_addon";
/// Recompute.
pub const RECOMPUTE: ScopeId = "run_recompute";
/// Cancel.
pub const CANCEL: ScopeId = "run_cancel";

/// Foveation: the quads under the pointer first, the periphery coarser while the camera moves.
pub const FOVEATION: ScopeId = "run_foveation";
/// Motion: a coarse cover only while the view moves.
pub const MOTION: ScopeId = "run_motion";
/// Refine at rest: finer levels while the view holds still.
pub const REFINE: ScopeId = "run_refine";
/// Quads of hash colour after counted delays instead of the field.
pub const STAND_IN: ScopeId = "run_stand_in";
/// Where the field's quads are computed, as the Quad section's switch offers it: on the GPU or not.
pub const COMPUTE_ON: [(ScopeId, bool, &str); 2] =
    [("run_on_cpu", false, "CPU"), ("run_on_gpu", true, "GPU")];
/// The checkerboard's three states, as the Quad section's selector offers it (`engine::checkerboard`).
pub const CHECKERBOARD_STATES: [(ScopeId, Checkerboard, &str); 3] = [
    (
        "run_checker_permanent",
        Checkerboard::Permanent,
        "Permanent",
    ),
    (
        "run_checker_motion",
        Checkerboard::MotionOnly,
        "Motion only",
    ),
    ("run_checker_off", Checkerboard::Off, "Off"),
];
/// The focus's weight `w_f`, as the Quad section's selector offers it.
pub const FOCUS_WEIGHTS: [(ScopeId, f64, &str); 4] = [
    ("run_focus_0", 0.0, "0"),
    ("run_focus_1", 1.0, "1"),
    ("run_focus_2", 2.0, "2"),
    ("run_focus_4", 4.0, "4"),
];

/// `T_horizon`'s cap (Part 3): 200 until long horizons are measured for cost. Its floor is the escape window.
pub const T_CAP: f64 = 200.0;
/// `T_horizon`'s default, Part 3's.
pub const T_DEFAULT: f64 = 50.0;

/// `T_horizon`'s range: from one closure window to [`T_CAP`]. The floor is the escape window the engine runs with, the
/// contract's, not the draft's: the draft's window is not sent, and a floor read from it would let a `T` below the
/// engine's window through. The plan is unclear on the floor once the window is edited; chose the engine's value
/// until the window reaches the engine.
pub fn t_range(_draft: &Draft) -> (f64, f64) {
    (SimUniforms::default().escape_window, T_CAP)
}

/// The note beside `T_horizon` when a typed `T` below the floor `window` is refused.
pub fn t_reason(window: f64) -> String {
    format!("min {window}")
}

pub use engine::contract::sim_config::{Integrator, Regularisation, Stepper};

/// The regularisation selector: scope, value, label.
pub const REGULARISATIONS: [(ScopeId, Regularisation, &str); 4] = [
    (
        "run_reg_none",
        Regularisation::None,
        Regularisation::None.label(),
    ),
    (
        AARSETH,
        Regularisation::AarsethZare,
        Regularisation::AarsethZare.label(),
    ),
    (
        HEGGIE,
        Regularisation::Heggie,
        Regularisation::Heggie.label(),
    ),
    (
        "run_reg_logh",
        Regularisation::LogH,
        Regularisation::LogH.label(),
    ),
];

/// The stepper selector: scope, value, label.
pub const STEPPERS: [(ScopeId, Stepper, &str); 4] = [
    ("run_step_kdk", Stepper::Kdk, Stepper::Kdk.label()),
    (
        "run_step_yoshida4",
        Stepper::Yoshida4,
        Stepper::Yoshida4.label(),
    ),
    (
        "run_step_yoshida6",
        Stepper::Yoshida6,
        Stepper::Yoshida6.label(),
    ),
    ("run_step_rk4", Stepper::Rk4, Stepper::Rk4.label()),
];

pub use engine::contract::sim_config::EscapeRule;

/// The escape rule selector: scope, value, label, each the kernel's rule name.
pub const ESCAPE_RULES: [(ScopeId, EscapeRule, &str); 5] = [
    ("run_rule_fewbody", EscapeRule::Fewbody, "Fewbody"),
    ("run_rule_closure", EscapeRule::Closure, "Closure"),
    ("run_rule_energy", EscapeRule::EnergyFloor, "Energy floor"),
    (
        "run_rule_distance",
        EscapeRule::DistanceFloor,
        "Distance floor",
    ),
    ("run_rule_chazy", EscapeRule::Chazy, "Chazy"),
];

/// The quality selector: scope, mode, label.
pub const QUALITY_MODES: [(ScopeId, Mode, &str); 8] = [
    (QUALITY_AUTO, Mode::Auto, "Auto"),
    ("run_quality_potato", Mode::Tier(Tier::Potato), "Potato"),
    ("run_quality_low", Mode::Tier(Tier::Low), "Low"),
    ("run_quality_medium", Mode::Tier(Tier::Medium), "Medium"),
    (QUALITY_HIGH, Mode::Tier(Tier::High), "High"),
    ("run_quality_ultra", Mode::Tier(Tier::Ultra), "Ultra"),
    ("run_quality_extreme", Mode::Tier(Tier::Extreme), "Extreme"),
    (QUALITY_CUSTOM, Mode::Custom, "Custom"),
];

/// One text field: its scope, its contract name and its section.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Field {
    /// Its scope.
    pub id: ScopeId,
    /// Its contract name, as the window labels it.
    pub name: &'static str,
    /// Its section.
    pub section: ScopeId,
}

const fn field(id: ScopeId, name: &'static str, section: ScopeId) -> Field {
    Field { id, name, section }
}

/// `r_coll`, typed.
pub const R_COLL: ScopeId = "run_r_coll";

/// `r_coll`'s place in [`FIELDS`].
fn r_coll_index() -> usize {
    let at = FIELDS.iter().position(|f| f.id == R_COLL);
    at.expect("r_coll is a field")
}

/// The `SimUniforms` fields, in the order drawn, each under Part 3's name.
pub const FIELDS: [Field; 9] = [
    field("run_n_max", "N_max", INTEGRATION),
    field("run_r_sub", "r_sub", INTEGRATION),
    field("run_gamma_sub", "gamma_sub", INTEGRATION),
    field(R_COLL, "r_coll", INTEGRATION),
    field("run_r_close", "r_close", INTEGRATION),
    field("run_eps_e", "eps_E", INTEGRATION),
    field("run_eps_l", "eps_L", INTEGRATION),
    field("run_tau", "tau", ESCAPE),
    field("run_escape_window", "escape window", ESCAPE),
];

/// The quality knobs: the three drawn directly under Refinement, then the Custom frame's `N`: scope, label, knob.
pub const QUALITY_FIELDS: [(ScopeId, &str, Knob); 4] = [
    ("run_budget", "frame budget (ms)", Knob::FrameBudget),
    ("run_max_depth", "max depth", Knob::MaxRelDepth),
    ("run_ensemble", "ensemble E", Knob::E),
    ("run_n", "samples per quad axis N", Knob::N),
];

/// The target-utilisation ceiling (telemetry §6.4), a text field with no default.
pub const CEILING: Field = field("run_ceiling", "target-utilisation ceiling", REFINEMENT);

/// The split threshold `tau` on a footprint's ensemble spread, `SimConfig`'s `quality.tau`: not the escape's `tau`.
pub const SPLIT_TAU: Field = field("run_split_tau", "split threshold tau", REFINEMENT);

/// Why a typed split threshold is refused: no footprint's spread is above 1, so a `tau` past it splits nothing.
pub const SPLIT_TAU_RANGE: &str = "a number above 0, at most 1";

/// Every name the window gives a contract parameter, in the order drawn.
pub fn contract_names() -> Vec<&'static str> {
    let integration = FIELDS.iter().filter(|f| f.section == INTEGRATION);
    let escape = FIELDS.iter().filter(|f| f.section == ESCAPE);
    ["T_horizon", "Δ_sync"]
        .into_iter()
        .chain(integration.chain(escape).map(|f| f.name))
        .collect()
}

/// `v` as a field shows it: below 10⁻³ in exponent form (`1e-6`), which reads back to the same value.
pub fn number(v: f64) -> String {
    if v != 0.0 && v.abs() < 1e-3 {
        format!("{v:e}")
    } else {
        v.to_string()
    }
}

/// Field `id`'s value in `s`, as its text shows it.
pub fn value(id: &str, s: &SimUniforms) -> String {
    match id {
        "run_n_max" => s.n_max.to_string(),
        "run_r_sub" => number(s.r_sub),
        "run_gamma_sub" => number(s.gamma_sub),
        R_COLL => number(s.r_coll),
        "run_r_close" => number(s.r_close),
        "run_eps_e" => number(s.eps_e),
        "run_eps_l" => number(s.eps_l),
        "run_tau" => number(s.tau),
        "run_escape_window" => number(s.escape_window),
        _ => String::new(),
    }
}

/// The note for a typed value that is not a number.
pub const NOT_A_NUMBER: &str = "not a number";

/// `s` with field `id` set from `text`, or the refusal's few words.
pub fn set(id: &str, s: &SimUniforms, text: &str) -> Result<SimUniforms, String> {
    let text = text.trim();
    let parsed = || {
        text.parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
            .ok_or_else(|| NOT_A_NUMBER.to_owned())
    };
    let positive = |_: &str| {
        parsed().and_then(|v| {
            (v > 0.0)
                .then_some(v)
                .ok_or_else(|| "must be > 0".to_owned())
        })
    };
    // The generator's own refusals are long; the window shows a few words.
    let law = |r_sub: f64, gamma_sub: f64, n_max: u32| {
        if n_max == 0 {
            return Err("min 1".to_owned());
        }
        if r_sub <= 0.0 || gamma_sub <= 0.0 {
            return Err("must be > 0".to_owned());
        }
        s.with_substep_law(r_sub, gamma_sub, n_max)
            .map_err(|_| "too large".to_owned())
    };
    let mut out = *s;
    match id {
        "run_n_max" => {
            let n = text.parse::<u32>().map_err(|_| "whole number".to_owned())?;
            out = law(s.r_sub, s.gamma_sub, n)?;
        }
        "run_r_sub" => out = law(parsed()?, s.gamma_sub, s.n_max)?,
        "run_gamma_sub" => out = law(s.r_sub, parsed()?, s.n_max)?,
        R_COLL => {
            let v = parsed()?;
            if v < 0.0 {
                return Err("min 0".to_owned());
            }
            check_r_coll(v).map_err(|_| "too large".to_owned())?;
            out.r_coll = v;
        }
        "run_r_close" => out.r_close = positive("r_close")?,
        "run_eps_e" => out.eps_e = positive("eps_E")?,
        "run_eps_l" => out.eps_l = positive("eps_L")?,
        "run_tau" => out.tau = positive("tau")?,
        "run_escape_window" => {
            let v = positive("the escape window")?;
            if v > T_CAP {
                return Err(format!("max {T_CAP}"));
            }
            out.escape_window = v;
        }
        _ => {}
    }
    Ok(out)
}

/// The window's draft: the GUI's own, seeded from the contract's defaults.
#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    /// `T_horizon`.
    pub t_horizon: f64,
    /// `T_horizon`'s typed text.
    pub t_text: String,
    /// The last typed `T` refused, with its reason.
    pub t_refused: Option<String>,
    /// The other `SimUniforms` values; `r_coll` a mirror of the snapshot's `SimConfig::collision` that the app refreshes
    /// each frame ([`Draft::mirror_collision`]).
    pub sim: SimUniforms,
    /// The text fields' text, in [`FIELDS`]' order, then the ceiling's.
    pub text: Vec<String>,
    /// The field whose last typed value was refused, by its index in [`FIELDS`], with the note shown beside it.
    pub refused: Option<(usize, String)>,
    /// The occupant, a mirror of the snapshot's `SimConfig::integrator` that the app refreshes each frame
    /// ([`Draft::mirror_occupant`]); a pick is sent at once as a `SimField::Integrator`, a pair measured not to work
    /// too, shown with its warning.
    pub occupant: Integrator,
    /// The escape group, a mirror of the snapshot's `SimConfig::escape` that the app refreshes each frame
    /// ([`Draft::mirror`]); an edit of it is sent at once as a `SimField::Escape`, so the snapshot stays the one source.
    pub escape: Escape,
    /// `Δ_sync`'s typed text: the snapshot's value while the field is not being typed in.
    pub delta_text: String,
    /// Whether `Δ_sync`'s field has focus, so the snapshot does not overwrite what is being typed.
    pub delta_typing: bool,
    /// The last typed `Δ_sync` refused, with its reason.
    pub delta_refused: Option<String>,
    /// The quality selector and its settings.
    pub quality: Quality,
    /// `SimConfig`'s quality group, a mirror of the snapshot's that the app refreshes each frame
    /// ([`Draft::mirror_quality`]); a typed split threshold is sent at once as a `SimField::Quality`.
    pub resolve: engine::contract::sim_config::Quality,
    /// The split threshold's typed text.
    pub tau_text: String,
    /// The last typed split threshold refused, with its reason.
    pub tau_refused: Option<String>,
    /// Foveation, on by default.
    pub foveation: bool,
    /// A coarse cover only while the view moves, on by default.
    pub motion: bool,
    /// The adaptive tree below the view's cover at rest, on by default; off, the cover's quads alone.
    pub refine: bool,
    /// The focus's weight `w_f`.
    pub focus_weight: f64,
    /// Quads of hash colour instead of the field.
    pub stand_in: bool,
    /// The field's quads computed on the GPU.
    pub gpu: bool,
    /// Why the GPU cannot compute the field, where it cannot: shown beside the switch while GPU is chosen.
    pub gpu_refused: Option<String>,
    /// What the quads' source marched over the last frame and keeps between landings; `None` where there is no source.
    pub marched: Option<engine::quadtree::planner::MarchCount>,
    /// What the quads hold against their budget; `None` where there is no source.
    pub memory: Option<crate::side::MemoryReading>,
    /// The recompute's progress, from 0 to 1, once Recompute is pressed; `None` before, or after Cancel.
    pub progress: Option<f32>,
    /// Recompute was pressed since the app last took it: the engine side computes the field again.
    pub recompute: bool,
    /// Cancel was pressed since the app last took it: the engine side stops computing the field.
    pub cancel: bool,
}

impl Default for Draft {
    fn default() -> Self {
        let sim = SimUniforms::default();
        Self {
            t_horizon: sim.t_horizon,
            t_text: sim.t_horizon.to_string(),
            t_refused: None,
            text: FIELDS
                .iter()
                .map(|f| value(f.id, &sim))
                .chain([String::new()])
                .collect(),
            sim,
            refused: None,
            occupant: Integrator::default(),
            escape: Escape::default(),
            delta_text: sim.delta_sync.to_string(),
            delta_typing: false,
            delta_refused: None,
            quality: Quality::default(),
            resolve: Default::default(),
            tau_text: number(engine::contract::sim_config::Quality::default().tau),
            tau_refused: None,
            foveation: true,
            motion: true,
            refine: true,
            focus_weight: 1.0,
            stand_in: false,
            gpu: false,
            gpu_refused: None,
            marched: None,
            memory: None,
            progress: None,
            recompute: false,
            cancel: false,
        }
    }
}

/// How long the mock takes over a recompute, in seconds: the mock integrates nothing, so its progress is a clock.
pub const MOCK_RECOMPUTE_S: f32 = 2.0;

/// Joins the window's sections and elements to `tree`, in the order drawn.
pub fn register(tree: &mut ScopeTree) {
    for (id, label) in [
        (INTEGRATION, "Integration"),
        (ESCAPE, "Escape"),
        (REFINEMENT, "Refinement"),
        (QUAD, "Quad"),
        (ACTIONS, "Recompute"),
    ] {
        tree.register(Some(WINDOW), Scope::group(id, label));
    }
    let mut add = |parent, scope| tree.register(Some(parent), scope);
    add(
        INTEGRATION,
        Scope::value(T_HORIZON, "T_horizon", StepKind::Bounded),
    );
    add(INTEGRATION, Scope::text(T_TEXT, "T_horizon typed"));
    add(INTEGRATION, Scope::text(DELTA_SYNC, "Δ_sync"));
    for f in FIELDS.iter().filter(|f| f.section == INTEGRATION) {
        add(INTEGRATION, Scope::text(f.id, f.name));
    }
    for (id, _, label) in REGULARISATIONS {
        add(INTEGRATION, Scope::control(id, label));
    }
    for (id, _, label) in STEPPERS {
        add(INTEGRATION, Scope::control(id, label));
    }
    for (id, _, label) in ESCAPE_RULES {
        add(ESCAPE, Scope::control(id, label));
    }
    add(
        ESCAPE,
        Scope::control(STOP_ON_ESCAPE, "stop at the first label"),
    );
    for f in FIELDS.iter().filter(|f| f.section == ESCAPE) {
        add(ESCAPE, Scope::text(f.id, f.name));
    }
    for (id, _, label) in QUALITY_MODES {
        add(REFINEMENT, Scope::control(id, label));
    }
    for (id, label, _) in &QUALITY_FIELDS[..3] {
        add(REFINEMENT, Scope::text(id, label));
    }
    add(REFINEMENT, Scope::text(CEILING.id, CEILING.name));
    add(REFINEMENT, Scope::text(SPLIT_TAU.id, SPLIT_TAU.name));
    let (n_id, n_label, _) = QUALITY_FIELDS[3];
    add(REFINEMENT, Scope::text(n_id, n_label));
    add(REFINEMENT, Scope::control(FTLE, "FTLE"));
    for (id, _, label) in COMPUTE_ON {
        add(QUAD, Scope::control(id, label));
    }
    add(QUAD, Scope::control(FOVEATION, "foveation"));
    add(QUAD, Scope::control(MOTION, "motion"));
    add(QUAD, Scope::control(REFINE, "refine at rest"));
    for (id, _, label) in FOCUS_WEIGHTS {
        add(QUAD, Scope::control(id, label));
    }
    for (id, _, label) in CHECKERBOARD_STATES {
        add(QUAD, Scope::control(id, label));
    }
    add(QUAD, Scope::control(STAND_IN, "stand-in quads"));
    add(ACTIONS, Scope::control(RECOMPUTE, "Recompute"));
    add(ACTIONS, Scope::control(CANCEL, "Cancel"));
}

/// The edit that sends the draft's `T_horizon` as `SimField::Horizon`, the snapshot's `Δ_sync` kept, undoable; `None`
/// while the draft's `T` is the snapshot's `horizon`, so a Recompute that changes nothing adds nothing to undo.
pub fn horizon_edit(draft: &Draft, horizon: &Horizon) -> Option<SetField> {
    (draft.t_horizon != horizon.t).then_some(SetField {
        edit: Edit::Sim(SimField::Horizon(Horizon {
            t: draft.t_horizon,
            ..horizon.clone()
        })),
        no_history: false,
    })
}

/// The few words beside a typed `Δ_sync` the engine would refuse under the occupant `occupant` with `N_max` `n_max`:
/// outside its range, or under `none` not whole `dt_step` blocks or past the interval step cap.
pub fn delta_reason(v: f64, occupant: Integrator, n_max: u32) -> Option<String> {
    if check_delta_sync(v).is_err() {
        return Some(format!("in [{DELTA_SYNC_FLOOR}, {DELTA_SYNC_CEILING}]"));
    }
    if occupant.regularisation == Regularisation::None {
        match check_none_grid(v, n_max) {
            Err(DispatchError::NoneBlocks { .. }) => {
                return Some("whole dt_step under none".to_owned())
            }
            Err(_) => return Some("over the step cap under none".to_owned()),
            Ok(_) => {}
        }
    }
    None
}

/// A typed `Δ_sync`, against the snapshot's `horizon`: the edit that sends it, `T` kept, where the engine would march it
/// and it differs from the snapshot's; refused with its few words otherwise, the typed text kept beside them.
pub fn type_delta(draft: &mut Draft, text: &str, horizon: &Horizon) -> Option<SetField> {
    draft.delta_text = text.to_owned();
    let v = match text.trim().parse::<f64>() {
        Ok(v) if v.is_finite() => v,
        _ => {
            draft.delta_refused = Some(NOT_A_NUMBER.to_owned());
            return None;
        }
    };
    if let Some(reason) = delta_reason(v, draft.occupant, draft.sim.n_max) {
        draft.delta_refused = Some(reason);
        return None;
    }
    draft.delta_refused = None;
    draft.delta_text = v.to_string();
    (v != horizon.delta_sync).then(|| SetField {
        edit: Edit::Sim(SimField::Horizon(Horizon {
            delta_sync: v,
            ..horizon.clone()
        })),
        no_history: false,
    })
}

/// The edit that sends the draft's escape group, undoable.
fn escape_edit(escape: &Escape) -> SetField {
    SetField {
        edit: Edit::Sim(SimField::Escape(escape.clone())),
        no_history: false,
    }
}

/// Picks `rule`: its parameters at their defaults (none today), the stop option kept; one edit if the rule changed.
fn set_rule(draft: &mut Draft, rule: EscapeRule, edits: &mut Vec<SetField>) {
    if draft.escape.rule != rule {
        draft.escape = Escape {
            rule,
            params: Default::default(),
            stop_on_escape: draft.escape.stop_on_escape,
        };
        edits.push(escape_edit(&draft.escape));
    }
}

/// Picks the occupant `to`; one edit if it changed.
fn set_occupant(draft: &mut Draft, to: Integrator, edits: &mut Vec<SetField>) {
    if draft.occupant != to {
        draft.occupant = to;
        edits.push(SetField {
            edit: Edit::Sim(SimField::Integrator(to)),
            no_history: false,
        });
    }
}

/// Sets the stop option; one edit if it changed.
fn set_stop(draft: &mut Draft, stop: bool, edits: &mut Vec<SetField>) {
    if draft.escape.stop_on_escape != stop {
        draft.escape.stop_on_escape = stop;
        edits.push(escape_edit(&draft.escape));
    }
}

/// Joins the Refinement section's tier-dependent controls to `tree`, again each frame: Potato and Low's two add-ons in
/// place of the Custom frame's FTLE, which every other selection draws, so the keys reach only what is drawn.
pub fn join(tree: &mut ScopeTree, quality: &Quality) {
    match (takes_addons(quality.mode), tree.get(SPREAD_COPY).is_some()) {
        (true, false) => {
            tree.insert_after(FTLE, Scope::control(SPREAD_COPY, "spread copy"));
            tree.insert_after(SPREAD_COPY, Scope::control(FTLE_ADDON, "FTLE"));
            tree.remove(FTLE);
        }
        (false, true) => {
            tree.insert_after(FTLE_ADDON, Scope::control(FTLE, "FTLE"));
            tree.remove(SPREAD_COPY);
            tree.remove(FTLE_ADDON);
        }
        _ => {}
    }
}

/// Flips `addon` with the tier kept, and sends the quality group as one undoable edit.
fn toggle_addon(draft: &mut Draft, addon: Addon, edits: &mut Vec<SetField>) {
    let on = match addon {
        Addon::SpreadCopy => !draft.quality.addons.spread_copy,
        Addon::Ftle => !draft.quality.addons.ftle,
    };
    let mut quality = draft.quality.set_addon(addon, on);
    // The group goes whole: `tau` as the Run window holds it.
    quality.tau = draft.resolve.tau;
    draft.quality.addons.tau = quality.tau;
    draft.resolve = quality.clone();
    edits.push(SetField {
        edit: Edit::Sim(SimField::Quality(quality)),
        no_history: false,
    });
}

/// Sets the checkerboard's state, sending the quality group whole as an undoable edit, `tau` as the Run window holds it.
/// A change that is no change sends nothing.
fn set_checkerboard(draft: &mut Draft, to: Checkerboard, edits: &mut Vec<SetField>) {
    if draft.resolve.checkerboard == to {
        return;
    }
    draft.resolve.checkerboard = to;
    draft.quality.addons.checkerboard = to;
    edits.push(SetField {
        edit: Edit::Sim(SimField::Quality(draft.resolve.clone())),
        no_history: false,
    });
}

impl Draft {
    /// Refreshes the draft's escape group from the snapshot's, so an undo, a redo or a loaded record shows.
    pub fn mirror(&mut self, escape: &Escape) {
        self.escape = escape.clone();
    }

    /// Refreshes the draft's quality group from the snapshot's, so an undo, a redo or a loaded record shows; the typed
    /// text follows only a change, so a refused value stays beside its reason.
    pub fn mirror_quality(&mut self, quality: &engine::contract::sim_config::Quality) {
        self.quality.mirror(quality);
        if self.resolve != *quality {
            self.resolve = quality.clone();
            self.tau_text = number(quality.tau);
            self.tau_refused = None;
        }
    }

    /// Refreshes the draft's `r_coll` from the snapshot's, so an undo, a redo or a loaded record shows; the typed text
    /// follows only a change, so a refused value, or one still being typed, stays.
    pub fn mirror_collision(&mut self, collision: &Collision) {
        if self.sim.r_coll != collision.r_coll {
            self.sim.r_coll = collision.r_coll;
            let i = r_coll_index();
            self.text[i] = number(collision.r_coll);
            if matches!(self.refused, Some((at, _)) if at == i) {
                self.refused = None;
            }
        }
    }

    /// A typed `r_coll`: taken as [`Draft::type_field`] takes it, and then the undoable edit that sends it; `None` where
    /// it is refused or unchanged.
    pub fn type_r_coll(&mut self, text: &str) -> Option<SetField> {
        let before = self.sim.r_coll;
        self.type_field(R_COLL, text);
        let r_coll = self.sim.r_coll;
        (r_coll != before).then_some(SetField {
            edit: Edit::Sim(SimField::Collision(Collision { r_coll })),
            no_history: false,
        })
    }

    /// A typed split threshold: taken where it is above 0 and at most 1, and then the undoable edit that sends it,
    /// `None` where it is refused or unchanged.
    pub fn type_tau(&mut self, text: &str) -> Option<SetField> {
        self.tau_text = text.to_owned();
        let tau = match text.trim().parse::<f64>() {
            Ok(t) if t > 0.0 && t <= 1.0 => t,
            Ok(t) if t.is_nan() => {
                self.tau_refused = Some(NOT_A_NUMBER.to_owned());
                return None;
            }
            Ok(_) => {
                self.tau_refused = Some(SPLIT_TAU_RANGE.to_owned());
                return None;
            }
            Err(_) => {
                self.tau_refused = Some(NOT_A_NUMBER.to_owned());
                return None;
            }
        };
        self.tau_refused = None;
        if tau == self.resolve.tau {
            return None;
        }
        // The group goes whole: the add-ons as the Run window holds them, so a click and a typed `tau` in one frame
        // don't undo each other.
        self.resolve.tau = tau;
        self.resolve.spread_copy = self.quality.addons.spread_copy;
        self.resolve.ftle = self.quality.addons.ftle;
        self.quality.addons.tau = tau;
        Some(SetField {
            edit: Edit::Sim(SimField::Quality(self.resolve.clone())),
            no_history: false,
        })
    }

    /// Refreshes the draft's occupant from the snapshot's, so an undo, a redo or a loaded record shows.
    pub fn mirror_occupant(&mut self, integrator: &Integrator) {
        self.occupant = *integrator;
    }

    /// Seeds the draft's `T_horizon` from the snapshot's `horizon`, when the window opens.
    pub fn seed(&mut self, horizon: &Horizon) {
        self.t_horizon = horizon.t;
        self.t_text = horizon.t.to_string();
        self.t_refused = None;
    }

    /// A typed `T_horizon`: taken in the range, clamped to [`T_CAP`] above it, refused with [`t_reason`] below the
    /// floor, `T` unchanged then and the typed text kept beside the reason. Whether `T` changed.
    pub fn type_t(&mut self, text: &str) -> bool {
        let (lo, hi) = t_range(self);
        let before = self.t_horizon;
        self.t_text = text.to_owned();
        match text.trim().parse::<f64>() {
            Ok(t) if t.is_nan() => self.t_refused = Some(NOT_A_NUMBER.to_owned()),
            Ok(t) if t < lo => self.t_refused = Some(t_reason(lo)),
            Ok(t) => {
                self.t_horizon = t.min(hi);
                self.t_refused = None;
                self.t_text = self.t_horizon.to_string();
            }
            Err(_) => self.t_refused = Some(NOT_A_NUMBER.to_owned()),
        }
        self.t_horizon != before
    }

    /// A typed value for field `id`: taken if valid, else refused with its reason, the value kept.
    pub fn type_field(&mut self, id: &str, text: &str) {
        let Some(i) = FIELDS.iter().position(|f| f.id == id) else {
            return;
        };
        self.text[i] = text.to_owned();
        match set(id, &self.sim, text) {
            Ok(sim) => {
                self.sim = sim;
                self.refused = None;
            }
            Err(reason) => self.refused = Some((i, reason)),
        }
    }

    /// Advances the mock's recompute by `dt` seconds; Cancel's `None` stays `None`.
    pub fn tick(&mut self, dt: f32) {
        if let Some(p) = &mut self.progress {
            *p = (*p + dt / MOCK_RECOMPUTE_S).min(1.0);
        }
    }

    /// Whether a recompute is under way.
    pub fn running(&self) -> bool {
        matches!(self.progress, Some(p) if p < 1.0)
    }
}

/// Enter on control `id`, as its click, against the snapshot's `horizon`; Recompute's edit is pushed to `edits`.
pub fn activate(id: &str, draft: &mut Draft, horizon: &Horizon, edits: &mut Vec<SetField>) {
    if let Some((_, r, _)) = REGULARISATIONS.iter().find(|(i, _, _)| *i == id) {
        let to = Integrator {
            regularisation: *r,
            ..draft.occupant
        };
        set_occupant(draft, to, edits);
    } else if let Some((_, s, _)) = STEPPERS.iter().find(|(i, _, _)| *i == id) {
        let to = Integrator {
            stepper: *s,
            ..draft.occupant
        };
        set_occupant(draft, to, edits);
    } else if let Some((_, r, _)) = ESCAPE_RULES.iter().find(|(i, _, _)| *i == id) {
        set_rule(draft, *r, edits);
    } else if let Some((_, m, _)) = QUALITY_MODES.iter().find(|(i, _, _)| *i == id) {
        draft.quality.select(*m);
    } else if let Some((_, on, _)) = COMPUTE_ON.iter().find(|(i, _, _)| *i == id) {
        draft.gpu = *on;
    } else if let Some((_, w, _)) = FOCUS_WEIGHTS.iter().find(|(i, _, _)| *i == id) {
        draft.focus_weight = *w;
    } else if let Some((_, c, _)) = CHECKERBOARD_STATES.iter().find(|(i, _, _)| *i == id) {
        set_checkerboard(draft, *c, edits);
    } else {
        match id {
            FOVEATION => draft.foveation = !draft.foveation,
            MOTION => draft.motion = !draft.motion,
            REFINE => draft.refine = !draft.refine,
            STAND_IN => draft.stand_in = !draft.stand_in,
            STOP_ON_ESCAPE => {
                let stop = !draft.escape.stop_on_escape;
                set_stop(draft, stop, edits);
            }
            FTLE => draft.quality.toggle_ftle(),
            SPREAD_COPY | FTLE_ADDON if takes_addons(draft.quality.mode) => {
                let addon = if id == SPREAD_COPY {
                    Addon::SpreadCopy
                } else {
                    Addon::Ftle
                };
                toggle_addon(draft, addon, edits);
            }
            RECOMPUTE => {
                edits.extend(horizon_edit(draft, horizon));
                draft.progress = Some(0.0);
                draft.recompute = true;
            }
            CANCEL => {
                draft.progress = None;
                draft.cancel = true;
            }
            _ => {}
        }
    }
}

/// The arrows on `T_horizon`, in interaction mode: `Bounded` steps of its range. A step that would take `T` below the
/// floor sets it to the floor if `T` is above it, and otherwise leaves `T`; ↓ never raises `T`, ↑ stops at the cap.
pub fn adjust(adjust: &Adjust, draft: &mut Draft) {
    if adjust.scope != T_HORIZON {
        return;
    }
    let Base::OfRange(fraction) = adjust.delta() else {
        return;
    };
    let (lo, hi) = t_range(draft);
    let t = draft.t_horizon;
    let next = t + fraction * (hi - lo);
    draft.t_horizon = if fraction < 0.0 {
        if next >= lo {
            next
        } else if t > lo {
            lo
        } else {
            t
        }
    } else if t >= hi {
        t
    } else {
        next.min(hi)
    };
    draft.t_text = draft.t_horizon.to_string();
}

/// A short hover tip for a field whose name is cryptic, a few words.
pub fn tip(name: &str) -> Option<&'static str> {
    Some(match name {
        "T_horizon" => "end time",
        "Δ_sync" => "landing grid: how often the march is read",
        "N_max" => "max substeps per step",
        "r_sub" => "substep length scale",
        "gamma_sub" => "substep exponent",
        "r_coll" => "collision radius; 0 = off",
        "r_close" => "close-encounter radius",
        "eps_E" => "energy drift floor",
        "eps_L" => "angular momentum drift floor",
        "tau" => "escape threshold",
        "escape window" => "time the escape test spans",
        _ => return None,
    })
}

/// A row's label, with its hover tip where it has one.
fn label(ui: &mut Ui, name: &str) {
    let response = ui.add_sized(
        [FORM_LABEL_W, ui.spacing().interact_size.y],
        eframe::egui::Label::new(name),
    );
    if let Some(t) = tip(name) {
        response.on_hover_text(t);
    }
}

/// A refused entry's note, beside its field.
fn refused(ui: &mut Ui, note: &str) {
    ui.label(
        RichText::new(note)
            .color(ui.visuals().warn_fg_color)
            .small(),
    );
}

/// One `SimUniforms` field's row.
fn field_row(
    ui: &mut Ui,
    keys: &mut Keys<'_>,
    draft: &mut Draft,
    i: usize,
    edits: &mut Vec<SetField>,
) {
    let field = &FIELDS[i];
    ui.horizontal(|ui| {
        label(ui, field.name);
        let mut text = draft.text[i].clone();
        let edit = ui.add(TextEdit::singleline(&mut text).desired_width(80.0));
        if field.id == R_COLL {
            // Taken on leaving the box: each value sent is a recompute, and `0.` on the way to `0.002` is none asked for.
            draft.text[i] = text;
            if edit.lost_focus() {
                let t = draft.text[i].clone();
                edits.extend(draft.type_r_coll(&t));
            }
        } else if edit.changed() {
            draft.type_field(field.id, &text);
        }
        keys.place(field.id, &edit);
        if let Some((_, note)) = draft.refused.as_ref().filter(|(at, _)| *at == i) {
            refused(ui, note);
        }
        if field.id == R_COLL && caps_first(draft.occupant, &draft.sim) {
            let note = RichText::new("substeps cap first")
                .color(ui.visuals().warn_fg_color)
                .small();
            ui.label(note).on_hover_text(CAPS_FIRST);
        }
    });
}

/// The tip of the note beside `r_coll` ([`caps_first`]).
pub const CAPS_FIRST: &str =
    "below the separation where the substeps reach N_max: closer passes are marched under-resolved and flagged saturated";

/// Whether the substeps reach `N_max` at a separation above `r_coll`, so a pass between the two is under-resolved, not
/// a collision: under `none` alone, since no regularised march has an `N_max`.
pub fn caps_first(occupant: Integrator, sim: &SimUniforms) -> bool {
    occupant.regularisation == Regularisation::None && sim.r_coll < saturation_radius(sim)
}

/// The separation below which `N_sub = ⌈(r_sub/r)^γ_sub⌉` is `N_max`: `r_sub·(N_max − 1)^(−1/γ_sub)`.
pub fn saturation_radius(sim: &SimUniforms) -> f64 {
    sim.r_sub * libm::pow(f64::from(sim.n_max) - 1.0, -1.0 / sim.gamma_sub)
}

/// A selector row of selectable buttons; the clicked one is returned.
fn selector<T: Copy + PartialEq>(
    ui: &mut Ui,
    keys: &mut Keys<'_>,
    name: &str,
    options: &[(ScopeId, T, &str)],
    current: T,
) -> Option<T> {
    let mut picked = None;
    ui.horizontal_wrapped(|ui| {
        label(ui, name);
        for &(id, this, text) in options {
            let button = ui.add(Button::selectable(current == this, text));
            if button.clicked() {
                picked = Some(this);
            }
            keys.place(id, &button);
        }
    });
    picked
}

/// One quality knob's row: greyed under Auto or a tier, and a change switches to Custom from the shown values.
fn knob_row(ui: &mut Ui, keys: &mut Keys<'_>, q: &mut Quality, k: usize) {
    let (id, name, knob) = QUALITY_FIELDS[k];
    let i = Knob::ALL.iter().position(|x| *x == knob).expect("a knob");
    ui.horizontal(|ui| {
        label(ui, name);
        let mut text = q.text[i].clone();
        let mut edit = TextEdit::singleline(&mut text).desired_width(80.0);
        if q.greyed() {
            edit = edit.text_color(ui.visuals().weak_text_color());
        }
        let response = ui.add(edit);
        if response.changed() {
            q.touch(knob, &text);
        }
        keys.place(id, &response);
        if let Some((_, note)) = q.refused.as_ref().filter(|(at, _)| *at == knob) {
            refused(ui, note);
        }
    });
}

/// `v` in at most six decimals, trailing zeros dropped: `0.001`, `0.002`.
pub fn short(v: f64) -> String {
    let s = format!("{v:.6}");
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// Draws the window's content, against the snapshot's `horizon`; Recompute's edit is pushed to `edits`. Labels and
/// values only; a few words appear beside a field only when its entry is refused.
pub fn show(
    ui: &mut Ui,
    keys: &mut Keys<'_>,
    draft: &mut Draft,
    horizon: &Horizon,
    time_axis: Option<&crate::explore::time_mode::TimeAxis>,
    edits: &mut Vec<SetField>,
) {
    let dt = ui.input(|i| i.stable_dt).min(0.25);
    draft.tick(dt);
    if draft.running() {
        ui.ctx().request_repaint();
    }
    section(ui, keys, INTEGRATION, "Integration", |ui, keys| {
        integration(ui, keys, draft, horizon, edits);
        // The horizon row of a time-axis chart: `T` stays the top of the axis, and the window and warp sit beside it.
        if let Some(t) = time_axis {
            ui.label(RichText::new(t.horizon_row()).monospace());
            ui.label(
                RichText::new(format!(
                    "regularised: one boundary is Δ_sync, the finest row; strip reads {}",
                    t.strip()
                ))
                .small()
                .weak(),
            );
        }
    });
    section(ui, keys, ESCAPE, "Escape", |ui, keys| {
        if let Some(r) = selector(ui, keys, "rule", &ESCAPE_RULES, draft.escape.rule) {
            set_rule(draft, r, edits);
        }
        let mut stop_on = draft.escape.stop_on_escape;
        let stop = ui.add(Checkbox::new(&mut stop_on, "stop at the first label"));
        if stop.changed() {
            set_stop(draft, stop_on, edits);
        }
        keys.place(STOP_ON_ESCAPE, &stop);
        for i in (0..FIELDS.len()).filter(|&i| FIELDS[i].section == ESCAPE) {
            field_row(ui, keys, draft, i, edits);
        }
    });
    section(ui, keys, REFINEMENT, "Refinement", |ui, keys| {
        refinement(ui, keys, draft, edits)
    });
    section(ui, keys, QUAD, "Quad", |ui, keys| {
        if let Some(on) = selector(ui, keys, "compute on", &COMPUTE_ON, draft.gpu) {
            draft.gpu = on;
        }
        if let Some(why) = draft.gpu_refused.as_ref().filter(|_| draft.gpu) {
            refused(ui, why);
        }
        let mut foveation = draft.foveation;
        let fovea = ui.add(Checkbox::new(&mut foveation, "foveation"));
        if fovea.changed() {
            draft.foveation = foveation;
        }
        keys.place(FOVEATION, &fovea);
        let mut motion = draft.motion;
        let moving = ui.add(Checkbox::new(&mut motion, "coarse cover in motion"));
        if moving.changed() {
            draft.motion = motion;
        }
        keys.place(MOTION, &moving);
        let mut refine = draft.refine;
        let refining = ui.add(Checkbox::new(&mut refine, "refine at rest"));
        if refining.changed() {
            draft.refine = refine;
        }
        keys.place(REFINE, &refining);
        if let Some(w) = selector(ui, keys, "focus weight", &FOCUS_WEIGHTS, draft.focus_weight) {
            draft.focus_weight = w;
        }
        let shown = draft.resolve.checkerboard;
        if let Some(c) = selector(ui, keys, "checkerboard", &CHECKERBOARD_STATES, shown) {
            set_checkerboard(draft, c, edits);
        }
        let mut stand_in = draft.stand_in;
        let stand = ui.add(Checkbox::new(&mut stand_in, "stand-in quads"));
        if stand.changed() {
            draft.stand_in = stand_in;
        }
        keys.place(STAND_IN, &stand);
        if let Some(m) = draft.marched {
            ui.label(marched_line(&m));
            if draft.resolve.checkerboard != Checkerboard::Off {
                ui.label(checker_line(&m));
            }
        }
        for (name, value) in draft.memory.iter().flat_map(|m| m.rows()) {
            ui.horizontal(|ui| {
                label(ui, name);
                ui.label(value);
            });
        }
    });
    section(ui, keys, ACTIONS, "Recompute", |ui, keys| {
        ui.horizontal(|ui| {
            let recompute = ui.button("Recompute");
            if recompute.clicked() {
                activate(RECOMPUTE, draft, horizon, edits);
            }
            keys.place(RECOMPUTE, &recompute);
            let cancel = ui.button("Cancel");
            if cancel.clicked() {
                activate(CANCEL, draft, horizon, edits);
            }
            keys.place(CANCEL, &cancel);
        });
        let progress = draft.progress.unwrap_or(0.0);
        ui.add(ProgressBar::new(progress).show_percentage());
    });
}

fn integration(
    ui: &mut Ui,
    keys: &mut Keys<'_>,
    draft: &mut Draft,
    horizon: &Horizon,
    edits: &mut Vec<SetField>,
) {
    let (lo, hi) = t_range(draft);
    ui.horizontal(|ui| {
        label(ui, "T_horizon");
        // `Edits`: the slider never moves a `T` it did not drag. Its own value box is off: egui's box clamps a typed
        // value below the floor, which is to be refused instead.
        let slider = ui.add(
            Slider::new(&mut draft.t_horizon, lo..=hi)
                .clamping(SliderClamping::Edits)
                .show_value(false),
        );
        keys.place(T_HORIZON, &slider);
        // Live while dragged: each frame it moves `T` the horizon is sent, the drag one history entry.
        if slider.changed() {
            draft.t_text = draft.t_horizon.to_string();
            draft.t_refused = None;
            edits.extend(horizon_edit(draft, horizon));
        }
        let mut text = draft.t_text.clone();
        let typed = ui.add(TextEdit::singleline(&mut text).desired_width(56.0));
        if typed.changed() {
            draft.t_text = text;
        }
        if typed.lost_focus() {
            let t = draft.t_text.clone();
            if draft.type_t(&t) {
                edits.extend(horizon_edit(draft, horizon));
            }
        }
        keys.place(T_TEXT, &typed);
        if let Some(note) = &draft.t_refused {
            refused(ui, note);
        }
    });
    ui.horizontal(|ui| {
        label(ui, "Δ_sync");
        if !draft.delta_typing && draft.delta_refused.is_none() {
            draft.delta_text = horizon.delta_sync.to_string();
        }
        let mut text = draft.delta_text.clone();
        let typed = ui.add(TextEdit::singleline(&mut text).desired_width(80.0));
        draft.delta_typing = typed.has_focus();
        if typed.changed() {
            draft.delta_text = text;
        }
        if typed.lost_focus() {
            let t = draft.delta_text.clone();
            edits.extend(type_delta(draft, &t, horizon));
        }
        keys.place(DELTA_SYNC, &typed);
        if let Some(note) = &draft.delta_refused {
            refused(ui, note);
        }
    });
    for i in (0..FIELDS.len()).filter(|&i| FIELDS[i].section == INTEGRATION) {
        field_row(ui, keys, draft, i, edits);
    }
    let o = draft.occupant;
    if let Some(r) = selector(
        ui,
        keys,
        "regularisation",
        &REGULARISATIONS,
        o.regularisation,
    ) {
        let to = Integrator {
            regularisation: r,
            ..draft.occupant
        };
        set_occupant(draft, to, edits);
    }
    if let Some(s) = selector(ui, keys, "stepper", &STEPPERS, o.stepper) {
        let to = Integrator {
            stepper: s,
            ..draft.occupant
        };
        set_occupant(draft, to, edits);
    }
    if let Some(warning) = engine::field::occupant::warning(draft.occupant) {
        let note = RichText::new("measured bad")
            .color(ui.visuals().warn_fg_color)
            .small();
        ui.label(note).on_hover_text(warning);
    }
}

fn refinement(ui: &mut Ui, keys: &mut Keys<'_>, draft: &mut Draft, edits: &mut Vec<SetField>) {
    ui.horizontal(|ui| {
        label(ui, SPLIT_TAU.name);
        let mut text = draft.tau_text.clone();
        let typed = ui.add(TextEdit::singleline(&mut text).desired_width(80.0));
        if typed.changed() {
            draft.tau_text = text;
        }
        if typed.lost_focus() {
            let t = draft.tau_text.clone();
            edits.extend(draft.type_tau(&t));
        }
        keys.place(SPLIT_TAU.id, &typed);
        if let Some(note) = &draft.tau_refused {
            refused(ui, note);
        }
    });
    let q = &mut draft.quality;
    if let Some(m) = selector(ui, keys, "quality", &QUALITY_MODES, q.mode) {
        q.select(m);
    }
    for k in 0..3 {
        knob_row(ui, keys, q, k);
    }
    let ceiling = &mut draft.text[FIELDS.len()];
    ui.horizontal(|ui| {
        label(ui, CEILING.name);
        let edit = ui.add(
            TextEdit::singleline(ceiling)
                .hint_text(crate::explore::top_bar::ABSENT)
                .desired_width(80.0),
        );
        keys.place(CEILING.id, &edit);
    });
    let q = &mut draft.quality;
    knob_row(ui, keys, q, 3);
    if takes_addons(q.mode) {
        addons(ui, keys, draft, edits);
        return;
    }
    let mut ftle = q.shown().ftle;
    let name = if q.greyed() {
        RichText::new("FTLE").weak()
    } else {
        RichText::new("FTLE")
    };
    let check = ui.add(Checkbox::new(&mut ftle, name));
    if check.changed() {
        q.toggle_ftle();
    }
    keys.place(FTLE, &check);
}

/// Potato and Low's add-ons, live under their greyed tier: spread copy and FTLE, each a toggle that keeps the tier.
fn addons(ui: &mut Ui, keys: &mut Keys<'_>, draft: &mut Draft, edits: &mut Vec<SetField>) {
    for (id, addon, name) in [
        (SPREAD_COPY, Addon::SpreadCopy, "spread copy"),
        (FTLE_ADDON, Addon::Ftle, "FTLE"),
    ] {
        let a = &draft.quality.addons;
        let mut on = match addon {
            Addon::SpreadCopy => a.spread_copy,
            Addon::Ftle => a.ftle,
        };
        let check = ui.add(Checkbox::new(&mut on, name));
        if check.changed() {
            toggle_addon(draft, addon, edits);
        }
        keys.place(id, &check);
    }
}

/// The Run window's readout of the checkerboard march, shown while the setting is not Off: the texels the jobs that
/// landed over the last frame marched, of those they delivered.
pub fn checker_line(m: &engine::quadtree::planner::MarchCount) -> String {
    format!(
        "texels marched this frame: {} of {}",
        m.texels_marched, m.texels
    )
}

/// The Run window's readout of the march: the landings the quads' jobs marched over the last frame, how many jobs went
/// on from a kept march and how many began at 0, and the marches kept with their bytes.
pub fn marched_line(m: &engine::quadtree::planner::MarchCount) -> String {
    let dropped = if m.over_budget > 0 {
        format!(" · {} dropped for memory", m.over_budget)
    } else {
        String::new()
    };
    format!(
        "landings marched this frame: {} · continued {} · from 0 {}\nkept marches: {} · {:.1} MiB{dropped}",
        m.landings,
        m.continued,
        m.from_zero,
        m.kept,
        m.kept_bytes as f64 / f64::from(1u32 << 20)
    )
}
