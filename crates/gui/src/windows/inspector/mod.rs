//! The Inspector's frame (render_gui_spec §G8; GUI_DESIGN_NOTES § "05 Inspector"; 05_inspectors.png): one IC, its
//! trajectory, one timeline. The tabs Inspect and Create & locate; the gauge buttons ([`gauge_buttons`]); the three
//! panes, 1 the IC ([`pane_ic`]: the bodies with their velocity arrows and ghost markers at the cursor), 2 the
//! canonical representative ([`pane_canonical`]: bodies with momentum arrows, or the shape sphere, with "ghost the gauge
//! transform" and the round-trip ghost), 3 the trajectory in real space ([`pane_real`]); one timeline scrubbing all
//! three ([`timeline`]); the readout row, the scalar readout at the cursor and the energy error and pair separation
//! plots ([`readouts`]); the measurement panel with the conditioning number ([`measurements`]); and Create & locate's
//! lock the view on it, centre a slice through it, mark it, keep it.
//!
//! **The engine** is reached through two entry points and no other: the picked IC through `computeIC`
//! (`EngineSide::inspect_ic`, when the window opens), and an edited one through `computeICState`
//! (`EngineSide::inspect_state`, once its edit is over). Each returns the orbit at f64 on the CPU with its path
//! ([`Orbit`]); pane 3, the scalar readout and the plots read it at the cursor.
//!
//! **The cursor** is `ViewUI.inspector.t_cursor`, not the window's: one time for all three panes, independent of the
//! survey's playhead ([`timeline`]). Panes 1 and 2 are computed from the IC pane 1 holds ([`State::ic`]) on every frame,
//! so an edit, a handle or a preset moves both at once; the orbit follows once the engine has integrated the edit.
//!
//! Pane 3 is the Trajectory panel's view widget, so it takes its pointer: a drag pans and the wheel zooms about the
//! pointer, and a double-click restores a pane's default; the window's own [`trajectory::Views`].

pub mod gauge_buttons;
pub mod measurements;
pub mod pane_canonical;
pub mod pane_ic;
pub mod pane_real;
pub mod readouts;
pub mod timeline;

use eframe::egui::{self, vec2, Button, CollapsingHeader, Rect, RichText, Sense, Ui};
use engine::contract::sample::Sample;
use engine::contract::set_field::SetField;
use engine::contract::sim_config::Latent;
use engine::contract::view_ui::KeptOrbits;
use engine::inspector::canonical::{canonical, ghost, Gauge};
use engine::inspector::ic_edit::{PlainIc, SplitMix};
use engine::inspector::readouts::Orbit;

use crate::explore::trajectory;
use crate::keyboard::scopes::{Adjust, Base, Scope, ScopeId, ScopeTree, StepKind};
use crate::windows::{note, Keys};

/// The window's scope.
pub const WINDOW: ScopeId = "win_inspector";
/// Its title, as 05_inspectors.png's.
pub const TITLE: &str = "Inspector";

/// The tabs' section.
pub const TABS: ScopeId = "in_tabs";
/// Inspect.
pub const INSPECT: ScopeId = "in_inspect";
/// Create & locate.
pub const CREATE: ScopeId = "in_create";
/// The gauge buttons' section.
pub const GAUGE: ScopeId = "in_gauge";
/// The panes' section.
pub const PANES: ScopeId = "in_panes";
/// The timeline's section.
pub const TIMELINE_SECTION: ScopeId = "in_timeline_section";
/// The timeline.
pub const TIMELINE: ScopeId = "in_timeline";
/// Play, on the timeline.
pub const PLAY: ScopeId = "in_play";
/// Step back a point of the path.
pub const STEP_BACK: ScopeId = "in_step_back";
/// Step on a point of the path.
pub const STEP: ScopeId = "in_step";
/// Ghost the gauge transform.
pub const GHOST: ScopeId = "in_ghost";
/// Listen.
pub const LISTEN: ScopeId = "in_listen";
/// Locate's section.
pub const LOCATE: ScopeId = "in_locate";
/// The readout row's section.
pub const READOUTS: ScopeId = "in_readouts";
/// The scalar readout at the cursor.
pub const AT_CURSOR: ScopeId = "in_at_cursor";
/// The plots.
pub const PLOTS: ScopeId = "in_plots";
/// The measurement panel.
pub const MEASUREMENTS: ScopeId = "in_measurements";

pub use gauge_buttons::{BOOST, GAUGE_IDS, ROTATE_DEG, SCALE};
/// The three panes, in order, with their captions (05_inspectors.png).
pub const PANE_IDS: [(ScopeId, &str); 3] = [
    ("in_pane_ic", "1 · the IC · drag bodies and arrows"),
    (
        "in_pane_canonical",
        "2 · canonical · the class representative",
    ),
    (
        "in_pane_trajectory",
        "3 · its trajectory · real space · CoM frame",
    ),
];
/// The canonical pane's views: the bodies with their momentum arrows, or the shape sphere, mass-weighted and unwrapped.
pub const BODIES: ScopeId = "in_bodies";
/// See [`BODIES`].
pub const SPHERE: ScopeId = "in_sphere";
/// Locate's buttons, in order, each with whether the mock acts on it.
pub const LOCATE_IDS: [(ScopeId, &str, bool); 4] = [
    ("in_lock", "Lock view on this IC", false),
    ("in_centre", "Centre slice through it", true),
    ("in_mark", "Mark it in the figure", false),
    ("in_keep", "Keep", true),
];
/// The panes' line with no IC.
pub const NO_IC: &str = "no IC";
/// The line under the panes when the picked IC has no orbit: the engine side refused it.
pub const NO_ORBIT: &str = "no orbit";
/// The line under the panes when the last edit has no orbit: pane 3 is the IC before it.
pub const EDIT_DROPPED: &str = "this edit has no orbit: pane 3 shows the IC before it";
/// The timeline's hover tip.
pub const TIMELINE_TIP: &str = "One timeline for all three panes";

/// The Inspector's own state: the GUI's.
#[derive(Clone, Debug, PartialEq)]
pub struct State {
    /// The sample the window opened on: the picked pixel's IC, its place on the figure and its F₂ word.
    pub sample: Option<Sample>,
    /// The orbit pane 3, the scalar readout and the plots read: the picked IC's through `computeIC`, then each edit's
    /// through `computeICState`.
    pub orbit: Option<Orbit>,
    /// The picked pixel's F₂ word, until an edit: the orbit an edit gets is marched without one.
    pub word: Option<String>,
    /// The IC pane 1 draws and edits, the sample's IC as plain bodies and then what the drags and the popover made of
    /// it; the sample's orbit follows it once the engine has integrated the edit.
    pub ic: Option<PlainIc>,
    /// Pane 1's pointer state: the popover, the frame held under a drag, and an edit the engine has not seen.
    pub edit: pane_ic::Edit,
    /// The last edit has no orbit: it has no latent point or the engine side returned none. Pane 3 and the readouts are
    /// still the orbit of the IC before it, and the window says so.
    pub unintegrated: bool,
    /// Create & locate (`true`) or Inspect.
    pub create: bool,
    /// The canonical pane's sphere (`true`) or its bodies.
    pub sphere: bool,
    /// Listen.
    pub listen: bool,
    /// Ghost the gauge transform: pane 2 shows the IC stepped through translate, boost, rotate and scale.
    pub ghost: bool,
    /// The ghost's clock, in seconds, in `[0, `[`pane_canonical::HOLD_END`]`)`.
    pub ghost_clock: f64,
    /// The step the ghost is held after (1 to 4), for a still; `None` lets it run.
    pub ghost_stage: Option<usize>,
    /// The IC the window opened on: what Reset returns to.
    pub home: Option<PlainIc>,
    /// Randomise's generator: seeded, so a run replays.
    pub rng: SplitMix,
    /// Whether the timeline plays.
    pub playing: bool,
    /// The time source's seconds at the last frame.
    pub last_seconds: Option<f64>,
    /// Pane 3's view: real space.
    pub views: trajectory::Views,
    /// Pane 2's sphere as the initial-condition constructor.
    pub constructor: pane_canonical::Constructor,
}

impl Default for State {
    fn default() -> Self {
        Self {
            sample: None,
            orbit: None,
            word: None,
            ic: None,
            edit: pane_ic::Edit::default(),
            unintegrated: false,
            create: false,
            sphere: false,
            listen: false,
            ghost: false,
            ghost_clock: 0.0,
            ghost_stage: None,
            home: None,
            rng: SplitMix(RANDOMISE_SEED),
            playing: false,
            last_seconds: None,
            views: trajectory::Views::default(),
            constructor: pane_canonical::Constructor::default(),
        }
    }
}

/// Randomise's seed on a fresh window.
pub const RANDOMISE_SEED: u64 = 1;

impl State {
    /// Seeds the window with `sample`, no orbit yet; the IC it opens on is Reset's.
    pub fn seed(&mut self, sample: Option<&Sample>) {
        let ic = sample.map(|s| PlainIc::of_latent(&s.ic));
        *self = Self {
            sample: sample.cloned(),
            word: sample.map(|s| s.f2_word.clone()),
            ic,
            home: ic,
            rng: self.rng,
            ..Self::default()
        };
    }

    /// The orbit `computeIC` gave the picked IC, or none where the engine side refused it.
    pub fn opened(&mut self, orbit: Option<Orbit>) {
        self.unintegrated = false;
        self.orbit = orbit;
    }

    /// Whether pane 1's IC is no longer the one the window opened on: an edit, a gauge button or Randomise moved it.
    pub fn edited(&self) -> bool {
        self.ic != self.home
    }

    /// The `z` Centre moves the slice to: the picked sample's until pane 1 is edited, then the edited IC's. `None` with
    /// no IC, or an edit with no latent point.
    pub fn centre_z(&self) -> Option<Latent> {
        // Don't decode the picked IC through `PlainIc::latent` too: its round trip is not bitwise, and Centre on an
        // unedited IC must land on the picked pixel's own `z`.
        if self.edited() {
            self.ic.as_ref().and_then(PlainIc::latent)
        } else {
            self.sample.as_ref().map(|s| s.ic)
        }
    }

    /// Whether Keep acts: it keeps the picked sample, which is not the orbit once pane 1 is edited.
    pub fn keeps(&self) -> bool {
        self.sample.is_some() && !self.edited()
    }

    /// The IC pane 1 was edited to, once its edit is over (a drag released, a popover field changed): for the app to
    /// integrate through the engine side's `computeICState` and hand back to [`State::integrated`]. `None` while nothing
    /// is pending, or where the edit has no state to march (a mass off 0, a value not finite).
    pub fn take_request(&mut self) -> Option<PlainIc> {
        if !std::mem::take(&mut self.edit.stale) {
            return None;
        }
        let ic = self
            .ic
            .filter(|ic| engine::inspector::readouts::as_built(ic).is_some());
        self.unintegrated = ic.is_none();
        ic
    }

    /// The orbit the engine integrated for the edit: pane 3, the scalar readout and the plots show it, pane 1 keeps the
    /// IC as edited, and the cursor `t` stays where it was, kept on the new orbit.
    pub fn integrated(&mut self, orbit: Orbit, t: &mut f64) {
        self.unintegrated = false;
        self.word = None;
        timeline::scrub(t, *t, Some(&orbit));
        self.orbit = Some(orbit);
    }

    /// One frame at `seconds`: the ghost runs on while it is on and not held, and the cursor `t` plays on at one `t` a
    /// second, stopping at the orbit's end.
    pub fn advance(&mut self, seconds: f64, t: &mut f64) {
        let dt = self
            .last_seconds
            .map_or(0.0, |last| (seconds - last).max(0.0));
        self.last_seconds = Some(seconds);
        if self.ghost && self.ghost_stage.is_none() {
            self.ghost_clock = (self.ghost_clock + dt).rem_euclid(pane_canonical::HOLD_END);
        }
        let span = timeline::span(self.orbit.as_ref());
        if self.playing {
            *t = (*t + dt).min(span);
            if *t >= span {
                self.playing = false;
            }
        }
    }

    /// Whether the window moves by itself, so the app asks for frames: with an IC, the ghost running or the timeline
    /// playing.
    pub fn moving(&self) -> bool {
        self.sample.is_some() && ((self.ghost && self.ghost_stage.is_none()) || self.playing)
    }

    /// The ghost's step and fraction: the held stage, else the clock's.
    pub fn ghost_at(&self) -> (usize, f64) {
        self.ghost_stage.map_or_else(
            || pane_canonical::stage_at(self.ghost_clock),
            |k| (k.min(4), 0.0),
        )
    }

    /// The cursor `t` moved `by` states of the orbit's path, kept on it, and paused.
    pub fn step(&mut self, by: i64, t: &mut f64) {
        let Some(orbit) = &self.orbit else {
            return;
        };
        let n = orbit.times.len();
        if n < 2 {
            return;
        }
        let i = orbit.index_at(*t) as i64;
        let j = (i + by).clamp(0, n as i64 - 1);
        *t = orbit.times[j as usize];
        self.playing = false;
    }
}

/// Joins the window's sections and elements to `tree`, in order.
pub fn register(tree: &mut ScopeTree) {
    tree.register(Some(WINDOW), Scope::group(TABS, "tabs"));
    tree.register(Some(TABS), Scope::control(INSPECT, "Inspect"));
    tree.register(Some(TABS), Scope::control(CREATE, "Create & locate"));
    tree.register(Some(WINDOW), Scope::group(GAUGE, "gauge"));
    for (id, label, acts) in GAUGE_IDS {
        let scope = if acts {
            Scope::control(id, label)
        } else {
            Scope::disabled(id, label)
        };
        tree.register(Some(GAUGE), scope);
    }
    tree.register(Some(WINDOW), Scope::group(PANES, "panes"));
    for (id, label) in PANE_IDS {
        tree.register(Some(PANES), Scope::value(id, label, StepKind::TimeStep));
    }
    tree.register(Some(PANES), Scope::control(BODIES, "bodies"));
    tree.register(Some(PANES), Scope::control(SPHERE, "sphere"));
    tree.register(
        Some(PANES),
        Scope::control(GHOST, "ghost the gauge transform"),
    );
    tree.register(Some(WINDOW), Scope::group(TIMELINE_SECTION, "timeline"));
    tree.register(
        Some(TIMELINE_SECTION),
        Scope::value(TIMELINE, "timeline", StepKind::TimeStep),
    );
    tree.register(Some(TIMELINE_SECTION), Scope::control(PLAY, "play"));
    tree.register(
        Some(TIMELINE_SECTION),
        Scope::control(STEP_BACK, "step back"),
    );
    tree.register(Some(TIMELINE_SECTION), Scope::control(STEP, "step"));
    tree.register(Some(TIMELINE_SECTION), Scope::control(LISTEN, "listen"));
    tree.register(Some(WINDOW), Scope::group(READOUTS, "readouts"));
    tree.register(Some(WINDOW), Scope::group(AT_CURSOR, "at the cursor"));
    tree.register(Some(WINDOW), Scope::group(PLOTS, "plots"));
    tree.register(Some(WINDOW), Scope::group(MEASUREMENTS, "measurements"));
    tree.register(Some(WINDOW), Scope::group(LOCATE, "Locate"));
    for (id, label, acts) in LOCATE_IDS {
        let scope = if acts {
            Scope::control(id, label)
        } else {
            Scope::disabled(id, label)
        };
        tree.register(Some(LOCATE), scope);
    }
}

/// Enter on control `id`, as its click, the cursor `t`: centre pushes its `SetField` to `edits`, keep keeps the sample
/// in `kept`.
pub fn activate(
    id: &str,
    state: &mut State,
    t: &mut f64,
    kept: &mut KeptOrbits,
    edits: &mut Vec<SetField>,
) {
    if gauge_buttons::act(id, state) {
        return;
    }
    match id {
        INSPECT => state.create = false,
        CREATE => state.create = true,
        BODIES => state.sphere = false,
        SPHERE => state.sphere = true,
        LISTEN => state.listen = !state.listen,
        GHOST => state.ghost = !state.ghost,
        PLAY => {
            if let Some(o) = &state.orbit {
                // Play at the end starts over.
                if !state.playing && *t >= o.span() {
                    *t = 0.0;
                }
                state.playing = !state.playing;
            }
        }
        STEP_BACK => state.step(-1, t),
        STEP => state.step(1, t),
        "in_centre" => {
            if let Some(z) = state.centre_z() {
                edits.push(crate::explore::manifold_view::z0_edit(z));
            }
        }
        "in_keep" => {
            if let Some(s) = state.sample.as_ref().filter(|_| state.keeps()) {
                if !kept.orbits.contains(s) && kept.orbits.len() < trajectory::MAX_KEPT {
                    kept.orbits.push(s.clone());
                }
            }
        }
        _ => {}
    }
}

/// The arrows on a pane or the timeline, in interaction mode: `TimeStep` steps of the orbit's span, the cursor `t` kept
/// on it.
pub fn adjust(adjust: &Adjust, state: &mut State, t: &mut f64) {
    let scrubs = adjust.scope == TIMELINE || PANE_IDS.iter().any(|(p, _)| *p == adjust.scope);
    let (Some(orbit), Base::OfRange(fraction), true) = (&state.orbit, adjust.delta(), scrubs)
    else {
        return;
    };
    timeline::scrub(t, *t + fraction * orbit.span(), Some(orbit));
}

/// A row of buttons, each `(id, label, selected, enabled)`, placed with their section's scope; a click pushes the id to
/// `clicked`.
fn row(
    ui: &mut Ui,
    keys: &mut Keys<'_>,
    section: ScopeId,
    items: &[(ScopeId, &str, bool, bool)],
    clicked: &mut Vec<ScopeId>,
) {
    let response = ui
        .horizontal_wrapped(|ui| {
            for &(id, label, selected, enabled) in items {
                let button = ui.add_enabled(enabled, Button::selectable(selected, label));
                if button.clicked() {
                    clicked.push(id);
                }
                keys.place(id, &button);
            }
        })
        .response;
    keys.place_rect(ui, section, response.rect);
}

/// Pane 2 on `rect`: the representative of `ic`, recomputed from it, as bodies or the sphere (the constructor's, under
/// `constructor`'s view); with `ghost` (the gauge's step and fraction) the IC stepped toward it instead.
pub fn draw_pane_2(
    ui: &Ui,
    rect: Rect,
    ic: &PlainIc,
    (sphere, constructor): (bool, &pane_canonical::Constructor),
    ghost_at: Option<(usize, f64)>,
) {
    let Some(rep) = canonical(ic) else {
        return;
    };
    if let (Some(at), Some(gauge)) = (ghost_at, Gauge::of(ic)) {
        pane_canonical::draw_gauge_ghost(ui, rect, &gauge, &rep, at);
    } else if sphere {
        pane_canonical::draw_constructor(ui, rect, ic, constructor);
    } else {
        pane_canonical::draw_bodies(ui, rect, &rep);
    }
}

/// A grid of `(name, value)` rows in the readouts' monospace, a row with no value a heading.
fn grid<N: AsRef<str>>(ui: &mut Ui, id: &str, rows: &[(N, String)]) {
    egui::Grid::new(id).show(ui, |ui| {
        for (name, value) in rows {
            if value.is_empty() {
                ui.label(RichText::new(name.as_ref()).strong());
            } else {
                ui.label(RichText::new(name.as_ref()).monospace().weak());
                ui.label(RichText::new(value).monospace());
            }
            ui.end_row();
        }
    });
}

/// A section under a collapsing heading `title`, open by default, placed with its scope `id`.
fn section(ui: &mut Ui, keys: &mut Keys<'_>, id: ScopeId, title: &str, add: impl FnOnce(&mut Ui)) {
    let shown = CollapsingHeader::new(RichText::new(title).strong())
        .id_salt(id)
        .default_open(true)
        .show(ui, add);
    let rect = shown.body_response.map_or(shown.header_response.rect, |b| {
        shown.header_response.rect.union(b.rect)
    });
    keys.place_rect(ui, id, rect);
}

/// Draws the window's content, the cursor `t`; its clicks act as Enter does.
pub fn show(
    ui: &mut Ui,
    keys: &mut Keys<'_>,
    state: &mut State,
    t: &mut f64,
    (kept, edits): (&mut KeptOrbits, &mut Vec<SetField>),
) {
    let mut clicked: Vec<ScopeId> = Vec::new();
    row(
        ui,
        keys,
        TABS,
        &[
            (INSPECT, "Inspect", !state.create, true),
            (CREATE, "Create & locate", state.create, true),
        ],
        &mut clicked,
    );
    let gauge: Vec<_> = GAUGE_IDS
        .iter()
        .map(|&(id, l, acts)| (id, l, false, acts))
        .collect();
    row(ui, keys, GAUGE, &gauge, &mut clicked);
    let i = state.orbit.as_ref().map_or(0, |o| o.index_at(*t));
    let panes = ui
        .scope(|ui| {
            let gap = ui.spacing().item_spacing.x;
            let side = ((ui.available_width() - 2.0 * gap) / 3.0).max(16.0);
            ui.horizontal(|ui| {
                for (k, (id, caption)) in PANE_IDS.iter().enumerate() {
                    let (rect, pane) =
                        ui.allocate_exact_size(vec2(side, side), Sense::click_and_drag());
                    ui.painter()
                        .rect_filled(rect, 0.0, ui.visuals().extreme_bg_color);
                    let pane = pane.on_hover_text(*caption);
                    keys.place(id, &pane);
                    if state.sample.is_none() {
                        continue;
                    }
                    let r = rect.width().min(rect.height()) / 2.0;
                    match k {
                        0 => {
                            if let Some(ic) = &mut state.ic {
                                let fitted = pane_ic::frame_of(ic);
                                let at = |edit: &pane_ic::Edit| pane_ic::Canvas {
                                    rect,
                                    frame: edit.frozen.unwrap_or(fitted),
                                };
                                pane_ic::interact(ui, &at(&state.edit), ic, &mut state.edit);
                                let canvas = pane_ic::Canvas {
                                    frame: state
                                        .edit
                                        .frozen
                                        .unwrap_or_else(|| pane_ic::frame_of(ic)),
                                    ..at(&state.edit)
                                };
                                let ghosts = state
                                    .orbit
                                    .as_ref()
                                    .map_or([None; 3], |o| pane_real::ghosts(ic, o, i));
                                pane_ic::draw(ui, &canvas, ic, &ghosts);
                                if let Some(g) = ghost(ic) {
                                    pane_canonical::draw_round_trip(ui, &canvas, &g);
                                }
                                pane_ic::popover(ui.ctx(), &canvas, ic, &mut state.edit);
                            }
                        }
                        1 => {
                            let ghost_at = state.ghost.then(|| state.ghost_at());
                            if let Some(ic) = &mut state.ic {
                                state.constructor.frame.observe(ic);
                                if state.sphere && ghost_at.is_none() {
                                    pane_canonical::interact_sphere(
                                        ui,
                                        rect,
                                        &pane,
                                        ic,
                                        &mut state.constructor,
                                        &mut state.edit.stale,
                                    );
                                }
                                draw_pane_2(
                                    ui,
                                    rect,
                                    ic,
                                    (state.sphere, &state.constructor),
                                    ghost_at,
                                );
                            }
                            if let (true, false, Some(orbit)) =
                                (state.sphere, state.ghost, &state.orbit)
                            {
                                let map =
                                    pane_canonical::SphereMap::viewed(rect, state.constructor.view);
                                timeline::sphere_hover(ui, &pane, &map, orbit, t);
                            }
                        }
                        _ => {
                            let real = &mut state.views.real;
                            trajectory::pan_zoom_input(ui, &pane, rect.center(), vec2(r, r), real);
                            if let Some(orbit) = &state.orbit {
                                pane_real::draw(ui, rect, orbit, i, &state.views.real);
                            }
                        }
                    }
                }
            });
            ui.horizontal(|ui| {
                for (id, label, on) in [
                    (BODIES, "bodies", !state.sphere),
                    (SPHERE, "sphere", state.sphere),
                ] {
                    let button = ui.add(Button::selectable(on, label));
                    if button.clicked() {
                        clicked.push(id);
                    }
                    keys.place(id, &button);
                }
                let ghost = ui.checkbox(&mut state.ghost, "ghost the gauge transform");
                keys.place(GHOST, &ghost);
            });
            if let (true, Some(ic)) = (state.sphere, &state.ic) {
                pane_canonical::draw_readout(ui, ic, &state.constructor);
            }
        })
        .response;
    keys.place_rect(ui, PANES, panes.rect);
    if state.sample.is_none() {
        note(ui, NO_IC);
    } else if state.unintegrated {
        note(ui, EDIT_DROPPED);
    } else if state.orbit.is_none() {
        note(ui, NO_ORBIT);
    }
    timeline::show(ui, keys, state, t, &mut clicked);
    if let Some(ic) = &state.ic {
        section(ui, keys, READOUTS, "Readouts", |ui| {
            grid(
                ui,
                "inspector readouts",
                &readouts::row(ic, state.orbit.as_ref(), state.word.as_deref()),
            );
        });
    }
    if let Some(orbit) = &state.orbit {
        section(ui, keys, AT_CURSOR, "At the cursor", |ui| {
            grid(ui, "inspector at cursor", &readouts::at_cursor(orbit, *t));
        });
        section(
            ui,
            keys,
            PLOTS,
            "Energy error |ΔE/E| · pair separations",
            |ui| {
                readouts::energy_plot(ui, orbit, *t);
                ui.horizontal(|ui| {
                    for (k, name) in readouts::pair_names().into_iter().enumerate() {
                        ui.label(
                            RichText::new(format!("r {name}"))
                                .monospace()
                                .color(readouts::pair_colour(k)),
                        );
                    }
                });
                readouts::separation_plot(ui, orbit, *t);
            },
        );
    }
    if let Some(ic) = &state.ic {
        section(ui, keys, MEASUREMENTS, "Measurements", |ui| {
            grid(ui, "inspector measurements", &measurements::rows(ic));
        });
    }
    let locate: Vec<_> = LOCATE_IDS
        .iter()
        .map(|&(id, l, acts)| {
            let on = match id {
                "in_keep" => state.keeps(),
                "in_centre" => state.centre_z().is_some(),
                _ => acts && state.sample.is_some(),
            };
            (id, l, false, on)
        })
        .collect();
    ui.label(RichText::new("▾ Locate").strong());
    row(ui, keys, LOCATE, &locate, &mut clicked);
    for id in clicked {
        activate(id, state, t, kept, edits);
    }
}
