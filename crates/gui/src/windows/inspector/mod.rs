//! The Inspector's frame (render_gui_spec §G8; GUI_DESIGN_NOTES § "05 Inspector"; 05_inspectors.png): one IC, its
//! trajectory, one timeline. The tabs Inspect and Create & locate; the gauge buttons ([`gauge_buttons`]); the three
//! panes, 1 the IC ([`pane_ic`]: the bodies 0, 1, 2 with their velocity arrows and ghost markers at the playhead), 2 the
//! canonical representative ([`pane_canonical`]: bodies with momentum arrows, or the shape sphere as the mass-weighted
//! equirectangular map, with "ghost the gauge transform" and the round-trip ghost), 3 the trajectory in real space; one
//! timeline scrubbing all three, with play, step and listen; the readouts (latent `z`, `α, β`, masses, `E · L_z`,
//! outcome, F₂ word, round trip, gauge, as trajectory_viewing §4's readout row); the energy error and pair separation
//! plots; and Create & locate's lock the view on it, centre a slice through it, mark it, keep it.
//!
//! Panes 1 and 2 are computed from the IC pane 1 holds ([`State::ic`]) on every frame, so an edit, a handle or a
//! preset moves both at once; the orbit pane 3 draws (and the readouts read) follows once the engine has integrated the
//! edit. Rotate, Scale and Boost move the IC and leave pane 2 and `z` as they were. Centre a slice through it sends one
//! `SetField` on `z₀`; keep it keeps the orbit, as the Trajectory panel's keep does. The panes' and the timeline's
//! arrows scrub the one timeline by `TimeStep`, in interaction mode; play runs it at one `t` a second, as the
//! Trajectory panel's play does, and step moves it a point of the orbit's path. The readouts are the sample's where it
//! has them (`z`, outcome, word, `E₀`, `α, β` as its shape-sphere point at `t = 0`, chart_decoder_contract Part 1), and
//! placeholder content where it does not: the masses as a softmax of `z[6:8]` and a pinned 0, `L_z` from the paths'
//! first step under them, the round trip a hash of the IC under 10⁻¹⁴, and the gauge error 0; the energy error grows to
//! the sample's `|ΔE/E|` as the pairs close, the real readouts being `computeIC`'s. The real round trip is on pane 1
//! and pane 2.
//!
//! Pane 3 is the Trajectory panel's view widget, so it takes its pointer: a drag pans and the wheel zooms about the
//! pointer, and a double-click restores a pane's default; the window's own [`trajectory::Views`].

pub mod gauge_buttons;
pub mod pane_canonical;
pub mod pane_ic;

use eframe::egui::{self, vec2, Button, Pos2, Rect, RichText, Sense, Slider, Stroke, Ui};
use engine::contract::sample::Sample;
use engine::contract::set_field::SetField;
use engine::contract::sim_config::Latent;
use engine::contract::view_ui::KeptOrbits;
use engine::inspector::canonical::{canonical, ghost, Gauge};
use engine::inspector::ic_edit::{PlainIc, SplitMix};

use crate::explore::trajectory::{self, index_at, BODY_COLOURS};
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
/// The line under the panes when the last edit has no orbit: pane 3 is the IC before it.
pub const EDIT_DROPPED: &str = "this edit has no orbit: pane 3 shows the IC before it";
/// The timeline's hover tip.
pub const TIMELINE_TIP: &str = "One timeline for all three panes";

/// The Inspector's own state: the GUI's.
#[derive(Clone, Debug, PartialEq)]
pub struct State {
    /// The IC inspected and its orbit.
    pub sample: Option<Sample>,
    /// The IC pane 1 draws and edits, the sample's IC as plain bodies and then what the drags and the popover made of
    /// it; the sample's orbit follows it once the engine has integrated the edit.
    pub ic: Option<PlainIc>,
    /// Pane 1's pointer state: the popover, the frame held under a drag, and an edit the engine has not seen.
    pub edit: pane_ic::Edit,
    /// The last edit has no orbit: it has no latent point or the engine side returned none. Pane 3 and the readouts are
    /// still the orbit of the IC before it, and the window says so.
    pub unintegrated: bool,
    /// The timeline's time.
    pub t: f64,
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
            ic: None,
            edit: pane_ic::Edit::default(),
            unintegrated: false,
            t: 0.0,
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
    /// Seeds the window with `sample`, its timeline at 0; the IC it opens on is Reset's.
    pub fn seed(&mut self, sample: Option<&Sample>) {
        let ic = sample.map(|s| PlainIc::of_latent(&s.ic));
        *self = Self {
            sample: sample.cloned(),
            ic,
            home: ic,
            rng: self.rng,
            ..Self::default()
        };
    }

    /// The latent point of the IC pane 1 was edited to, once its edit is over (a drag released, a popover field
    /// changed): for the app to integrate through the engine side's `computeIC` and hand back to
    /// [`State::integrated`]. `None` while nothing is pending, or where the edit has no latent point (a mass off 0, two
    /// bodies on one point).
    pub fn take_request(&mut self) -> Option<Latent> {
        if !std::mem::take(&mut self.edit.stale) {
            return None;
        }
        let z = self.ic.as_ref().and_then(PlainIc::latent);
        self.unintegrated = z.is_none();
        z
    }

    /// The orbit the engine integrated for the edit: panes 2 and 3 and the readouts show it, pane 1 keeps the IC as
    /// edited, and the timeline stays where it was, kept on the new orbit.
    pub fn integrated(&mut self, sample: Sample) {
        self.unintegrated = false;
        self.t = self.t.min(sample.path_t);
        self.sample = Some(sample);
    }

    /// One frame at `seconds`: the ghost runs on while it is on and not held, and the timeline plays on at one `t` a
    /// second, stopping at the orbit's end.
    pub fn advance(&mut self, seconds: f64) {
        let dt = self
            .last_seconds
            .map_or(0.0, |last| (seconds - last).max(0.0));
        self.last_seconds = Some(seconds);
        if self.ghost && self.ghost_stage.is_none() {
            self.ghost_clock = (self.ghost_clock + dt).rem_euclid(pane_canonical::HOLD_END);
        }
        let span = self.sample.as_ref().map_or(0.0, |s| s.path_t);
        if self.playing {
            self.t = (self.t + dt).min(span);
            if self.t >= span {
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

    /// The timeline moved `by` points of the orbit's path, kept on it, and paused.
    pub fn step(&mut self, by: i64) {
        let Some(sample) = &self.sample else {
            return;
        };
        let n = sample.shape.len();
        if n < 2 {
            return;
        }
        let i = index_at(self.t, sample.path_t, n) as i64;
        let j = (i + by).clamp(0, n as i64 - 1);
        self.t = sample.path_t * j as f64 / (n - 1) as f64;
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

/// Enter on control `id`, as its click: centre pushes its `SetField` to `edits`, keep keeps the orbit in `kept`.
pub fn activate(id: &str, state: &mut State, kept: &mut KeptOrbits, edits: &mut Vec<SetField>) {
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
            if let Some(s) = &state.sample {
                // Play at the end starts over.
                if !state.playing && state.t >= s.path_t {
                    state.t = 0.0;
                }
                state.playing = !state.playing;
            }
        }
        STEP_BACK => state.step(-1),
        STEP => state.step(1),
        "in_centre" => {
            if let Some(s) = &state.sample {
                edits.push(crate::explore::manifold_view::z0_edit(s.ic));
            }
        }
        "in_keep" => {
            if let Some(s) = &state.sample {
                if !kept.orbits.contains(s) && kept.orbits.len() < trajectory::MAX_KEPT {
                    kept.orbits.push(s.clone());
                }
            }
        }
        _ => {}
    }
}

/// The arrows on a pane or the timeline, in interaction mode: `TimeStep` steps of `[0, path_t]`, kept on it.
pub fn adjust(adjust: &Adjust, state: &mut State) {
    let scrubs = adjust.scope == TIMELINE || PANE_IDS.iter().any(|(p, _)| *p == adjust.scope);
    let (Some(sample), Base::OfRange(fraction), true) = (&state.sample, adjust.delta(), scrubs)
    else {
        return;
    };
    state.t = (state.t + fraction * sample.path_t).clamp(0.0, sample.path_t);
}

/// The minimum pair separation at each point of `sample`'s paths.
fn closest(sample: &Sample) -> Vec<f64> {
    let b = &sample.bodies;
    let n = b.iter().map(Vec::len).min().unwrap_or(0);
    (0..n)
        .map(|k| {
            [(0, 1), (1, 2), (0, 2)]
                .map(|(p, q): (usize, usize)| {
                    let (a, c) = (b[p][k], b[q][k]);
                    ((a[0] - c[0]).powi(2) + (a[1] - c[1]).powi(2)).sqrt()
                })
                .into_iter()
                .fold(f64::INFINITY, f64::min)
        })
        .collect()
}

/// The energy error over the orbit (placeholder content): growing from 0 to the sample's `|ΔE/E|`, each step by the
/// inverse of the pairs' closest separation there, so it climbs at the close encounters, as an integrator's does.
pub fn energy_error(sample: &Sample) -> Vec<f64> {
    let weights: Vec<f64> = closest(sample).iter().map(|d| 1.0 / d.max(1e-9)).collect();
    let total: f64 = weights.iter().sum::<f64>().max(f64::MIN_POSITIVE);
    let mut sum = 0.0;
    weights
        .iter()
        .map(|w| {
            sum += w;
            sample.energy_drift * sum / total
        })
        .collect()
}

/// The energy error plot: [`energy_error`] over the orbit, against its largest, in the hyperlink colour.
pub(crate) fn energy_plot(ui: &mut Ui, sample: &Sample) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, ui.visuals().extreme_bg_color);
    let e = energy_error(sample);
    let top = e.iter().copied().fold(f64::MIN_POSITIVE, f64::max);
    let n = e.len();
    let points: Vec<Pos2> = e
        .iter()
        .enumerate()
        .map(|(k, v)| {
            let x = rect.min.x + rect.width() * k as f32 / (n.max(2) - 1) as f32;
            egui::pos2(x, rect.max.y - rect.height() * (v / top) as f32)
        })
        .collect();
    painter.add(egui::Shape::line(
        points,
        Stroke::new(1.0, ui.visuals().hyperlink_color),
    ));
}

/// The masses (placeholder content): a softmax of `z[6]`, `z[7]` and a pinned 0, the mass block's two controls onto the
/// simplex (chart_decoder_contract Part 1, `D_mass`).
pub fn masses(sample: &Sample) -> [f64; 3] {
    let e = [sample.ic[6].exp(), sample.ic[7].exp(), 1.0];
    let sum: f64 = e.iter().sum();
    e.map(|x| x / sum)
}

/// `L_z` (placeholder content): `Σ m (x v_y − y v_x)` over the bodies under [`masses`], their velocities the paths'
/// first step over its `t`; 0 for a path under two points.
pub fn l_z(sample: &Sample) -> f64 {
    let m = masses(sample);
    let n = sample.bodies.iter().map(Vec::len).min().unwrap_or(0);
    if n < 2 {
        return 0.0;
    }
    let dt = sample.path_t / (n - 1) as f64;
    sample
        .bodies
        .iter()
        .zip(m)
        .map(|(path, m)| {
            let (a, b) = (path[0], path[1]);
            let v = [(b[0] - a[0]) / dt, (b[1] - a[1]) / dt];
            m * (a[0] * v[1] - a[1] * v[0])
        })
        .sum()
}

/// The readouts, in trajectory_viewing §4's order, each `(name, value)`, for the sample's IC.
pub fn readouts(s: &Sample) -> Vec<(&'static str, String)> {
    let z: Vec<String> = s.ic.iter().map(|v| format!("{v:+.3}")).collect();
    let [alpha, beta] = s.shape.first().copied().unwrap_or([f64::NAN; 2]);
    let m = masses(s);
    // A placeholder round trip, under 10⁻¹⁴ (the IC Inspector's verified bound, its scratchpad).
    let round_trip = 1e-15 * (1.0 + 9.0 * crate::defaults::hash(s.ic.iter().sum::<f64>()));
    vec![
        // Four to a line: the eight in one line are wider than the window.
        (
            "latent z",
            format!("{}\n{}", z[..4].join(" "), z[4..].join(" ")),
        ),
        ("α, β", format!("{alpha:.3} · {beta:.3}")),
        ("masses", format!("{:.3} · {:.3} · {:.3}", m[0], m[1], m[2])),
        ("E · L_z", format!("{:.3} · {:+.3}", s.e0, l_z(s))),
        (
            "outcome",
            s.fate.clone().unwrap_or_else(|| "undecided".into()),
        ),
        (
            "F₂ word",
            if s.f2_word.is_empty() {
                "—".to_owned()
            } else {
                s.f2_word.clone()
            },
        ),
        ("round trip", format!("{round_trip:.1e}")),
        ("gauge", format!("{:.1e}", 0.0)),
        ("|ΔE/E|", format!("{:.1e}", s.energy_drift)),
        ("min separation", format!("{:.1e}", s.min_separation)),
    ]
}

/// The pair separations over the orbit, each pair in its first body's colour.
pub(crate) fn separations(ui: &mut Ui, sample: &Sample) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, ui.visuals().extreme_bg_color);
    let b = &sample.bodies;
    let n = b.iter().map(Vec::len).min().unwrap_or(0);
    let pairs = [(0, 1), (1, 2), (0, 2)];
    let d = |p: usize, q: usize, k: usize| {
        let (a, c) = (b[p][k], b[q][k]);
        ((a[0] - c[0]).powi(2) + (a[1] - c[1]).powi(2)).sqrt()
    };
    let top = (0..n)
        .flat_map(|k| pairs.map(|(p, q)| d(p, q, k)))
        .fold(f64::MIN_POSITIVE, f64::max);
    for (p, q) in pairs {
        let points: Vec<Pos2> = (0..n)
            .map(|k| {
                let x = rect.min.x + rect.width() * k as f32 / (n.max(2) - 1) as f32;
                egui::pos2(x, rect.max.y - rect.height() * (d(p, q, k) / top) as f32)
            })
            .collect();
        painter.add(egui::Shape::line(points, Stroke::new(1.0, BODY_COLOURS[p])));
    }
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

/// Draws the window's content; its clicks act as Enter does.
pub fn show(
    ui: &mut Ui,
    keys: &mut Keys<'_>,
    state: &mut State,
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
    let i = state
        .sample
        .as_ref()
        .map_or(0, |s| index_at(state.t, s.path_t, s.shape.len()));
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
                    let Some(sample) = &state.sample else {
                        continue;
                    };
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
                                pane_ic::draw(ui, &canvas, ic, &pane_ic::ghosts(ic, sample, i));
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
                        }
                        _ => {
                            let real = &mut state.views.real;
                            trajectory::pan_zoom_input(ui, &pane, rect.center(), vec2(r, r), real);
                            trajectory::real_space(ui, rect, sample, i, &state.views.real);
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
    }
    let span = state.sample.as_ref().map_or(0.0, |s| s.path_t);
    let timeline = ui
        .scope(|ui| {
            let has = state.sample.is_some();
            // The scrubber on its own row, across the window; the transport, the time and listen under it.
            ui.spacing_mut().slider_width = ui.available_width();
            let scrub = ui.add_enabled(
                has,
                Slider::new(&mut state.t, 0.0..=span.max(f64::MIN_POSITIVE)).show_value(false),
            );
            let scrub = scrub.on_hover_text(TIMELINE_TIP);
            keys.place(TIMELINE, &scrub);
            ui.horizontal(|ui| {
                for (id, label, on) in [
                    // ⏵ and ⏴, a pair the font has both of.
                    (PLAY, if state.playing { "⏸" } else { "⏵" }, state.playing),
                    (STEP_BACK, "⏴ step", false),
                    (STEP, "step ⏵", false),
                ] {
                    let button = ui.add_enabled(has, Button::selectable(on, label));
                    if button.clicked() {
                        clicked.push(id);
                    }
                    keys.place(id, &button);
                }
                ui.label(RichText::new(format!("t {:.2} / {span:.2}", state.t)).monospace());
                let listen = ui.add(Button::selectable(state.listen, "listen"));
                if listen.clicked() {
                    clicked.push(LISTEN);
                }
                keys.place(LISTEN, &listen);
            });
        })
        .response;
    keys.place_rect(ui, TIMELINE_SECTION, timeline.rect);
    if let Some(s) = &state.sample {
        egui::Grid::new("inspector readouts").show(ui, |ui| {
            // The round trip is the edited IC's own, the ghost's error; the sample's row is a placeholder.
            let live = state.ic.as_ref().and_then(ghost).map(|g| g.error);
            for (name, value) in readouts(s) {
                let value = match (name, live) {
                    ("round trip", Some(e)) => format!("{e:.1e}"),
                    _ => value,
                };
                ui.label(RichText::new(name).monospace().weak());
                ui.label(RichText::new(value).monospace());
                ui.end_row();
            }
        });
        ui.label(RichText::new("▾ Energy error |ΔE/E|").strong());
        energy_plot(ui, s);
        ui.label(RichText::new("▾ Pair separations").strong());
        separations(ui, s);
    }
    let locate: Vec<_> = LOCATE_IDS
        .iter()
        .map(|&(id, l, acts)| (id, l, false, acts && state.sample.is_some()))
        .collect();
    ui.label(RichText::new("▾ Locate").strong());
    row(ui, keys, LOCATE, &locate, &mut clicked);
    for id in clicked {
        activate(id, state, kept, edits);
    }
}
