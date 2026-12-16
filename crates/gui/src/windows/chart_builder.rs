//! The Chart builder (render_gui_spec §G7; GUI_DESIGN_NOTES § "03 Chart builder"; 03_chartbuilder.png): the presets,
//! saved pairs of axes with their home values ([`presets`]); each axis's kind, a latent direction, a physical quantity or
//! a Burrau dimension ([`axes`]); the domain preview from the chart's own `validate` ([`domain_preview`]); a quick
//! render of the draft chart ([`quick_render`]), drawn for a 1D chart as a strip and a line ([`strip`]); and the footer, the check `q₁ · q₂ = 0`, the hidden directions and
//! the residual, with Revert and Apply ([`footer`]).
//!
//! The window edits a draft seeded from the chart when it opens. Apply sends one `SetField` on the basis, each axis
//! scaled back to the length it had, so the zoom is kept, turning about the pin while locked (§G4); the engine's chart
//! takes a latent plane only, so a physical or Burrau draft is previewed and saved, and Apply says it cannot send it.
//! Revert seeds the draft again.

use eframe::egui::{self, pos2, vec2, Rect, RichText, Sense, Ui, Vec2};
use engine::chart_preview;
use engine::contract::set_field::SetField;
use engine::contract::sim_config::{Latent, Plane};

use crate::explore::manifold_view::{basis_edit, AXES};
use crate::keyboard::scopes::{Adjust, Scope, ScopeId, ScopeTree, StepKind};
use crate::windows::{note, Keys};

pub mod axes;
pub mod composition;
pub mod domain_preview;
pub mod footer;
pub mod presets;
pub mod quick_render;
pub mod strip;

pub use axes::{unit, AxisDraft, Kind, AXIS_IDS, COMPONENT_RANGE, KINDS};
pub use presets::{builtin, Home, Preset};

/// The window's scope.
pub const WINDOW: ScopeId = "win_chart_builder";
/// Its title, as 03_chartbuilder.png's.
pub const TITLE: &str = "Chart builder";

/// The presets' section.
pub const PRESETS_SECTION: ScopeId = "cb_presets";
/// Revert and Apply.
pub const APPLY_SECTION: ScopeId = "cb_apply_section";
/// Save.
pub const SAVE: ScopeId = "cb_save";
/// Duplicate.
pub const DUPLICATE: ScopeId = "cb_duplicate";
/// Delete.
pub const DELETE: ScopeId = "cb_delete";
/// Revert.
pub const REVERT: ScopeId = "cb_revert";
/// Apply.
pub const APPLY: ScopeId = "cb_apply";

/// The most presets the list holds.
pub const MAX_PRESETS: usize = 16;
/// The presets' scopes, one per slot.
pub const PRESET_IDS: [ScopeId; MAX_PRESETS] = [
    "cb_preset_0",
    "cb_preset_1",
    "cb_preset_2",
    "cb_preset_3",
    "cb_preset_4",
    "cb_preset_5",
    "cb_preset_6",
    "cb_preset_7",
    "cb_preset_8",
    "cb_preset_9",
    "cb_preset_10",
    "cb_preset_11",
    "cb_preset_12",
    "cb_preset_13",
    "cb_preset_14",
    "cb_preset_15",
];

/// The builder's draft: the GUI's own.
#[derive(Debug)]
pub struct Draft {
    /// The two axes.
    pub axes: [AxisDraft; 2],
    /// The lengths `q₁` and `q₂` had, which the unit axes are put back at.
    pub scales: [f64; 2],
    /// The slice centre the chart is held at.
    pub z0: Latent,
    /// What is composed over the two axes: warps, extensions, the pair map, the holds.
    pub composition: chart_preview::Composition,
    /// The presets.
    pub presets: Vec<Preset>,
    /// The preset chosen, by index.
    pub preset: Option<usize>,
    /// Whether the axes were edited since the preset was chosen or saved.
    pub edited: bool,
    /// The two previews' rects as last drawn: the domain preview's and the quick render's.
    pub previews: Option<[Rect; 2]>,
    /// A note from the last Apply, or the refusal of the draft, if there is one.
    pub note: Option<String>,
    /// The coordinate pair and home values of the preset the last Apply sent, which the Manifold view's resets and Home
    /// read while its view is on that pair.
    pub applied_home: Option<((usize, usize), crate::explore::manifold_view::PresetHome)>,
    /// The domain preview's grid.
    pub domain: domain_preview::Preview,
    /// The quick render.
    pub quick: quick_render::Job,
    /// The decoder-bug warning the app has yet to log, and the one it last logged: a chart warns once, and again when
    /// the warning's text changes.
    pub warning: Option<String>,
    pub warned: Option<String>,
    /// The screen axis whose Time button was clicked this frame: the app enters the time axis there, or leaves it.
    pub time_click: Option<engine::time_coordinate::Axis>,
}

impl Default for Draft {
    fn default() -> Self {
        let presets = builtin();
        let first = presets.first().cloned().expect("the built-in presets");
        let scales = presets::scales_of(&first.plane());
        Self {
            axes: first.axes.clone(),
            scales,
            z0: first.home.base,
            composition: first.composition.clone(),
            presets,
            preset: Some(0),
            edited: false,
            previews: None,
            note: None,
            applied_home: None,
            domain: domain_preview::Preview::default(),
            quick: quick_render::Job::default(),
            warning: None,
            warned: None,
            time_click: None,
        }
    }
}

impl Draft {
    /// Seeds the draft from `plane`: each axis its direction, latent.
    pub fn seed(&mut self, plane: &Plane) {
        let latent = |q: &Latent| AxisDraft::latent(unit(q));
        self.axes = [latent(&plane.q1), latent(&plane.q2)];
        self.scales = presets::scales_of(plane);
        self.z0 = plane.z0;
        self.composition = chart_preview::Composition::default();
        self.preset = self.presets.iter().position(|p| {
            p.axes
                .iter()
                .zip(&self.axes)
                .all(|(a, b)| a.kind == Kind::Latent && a.q == b.q)
        });
        self.edited = false;
        self.note = None;
        self.applied_home = None;
    }

    /// The plane of the draft: `z₀`, and each latent axis's unit direction at the length it had.
    pub fn plane(&self) -> Plane {
        let at = |a: usize| unit(&self.axes[a].q).map(|x| x * self.scales[a]);
        Plane {
            z0: self.z0,
            q1: at(0),
            q2: at(1),
        }
    }

    /// The draft as the engine's preview takes it.
    pub fn engine(&self) -> chart_preview::Draft {
        let plane = self.plane();
        // The view's scale goes to the engine only where both axes are latent: a pair that names a quantity's row, the
        // registered `(z_μ1, α)`, reads a latent axis as the unit direction of its coordinate.
        let scaled = self.axes.iter().all(|a| a.kind == Kind::Latent);
        let axis = |a: usize, q: Latent| {
            let mut axis = self.axes[a].clone();
            axis.q = if scaled { q } else { unit(&axis.q) };
            axis.engine()
        };
        chart_preview::Draft {
            axes: [axis(0, plane.q1), axis(1, plane.q2)],
            composition: self.composition.clone(),
            z0: self.z0,
        }
    }

    /// The chart's name in the console: its two axes.
    pub fn chart_name(&self) -> String {
        let axis = |a: &AxisDraft| match a.kind {
            Kind::Latent => "latent".to_owned(),
            Kind::Physical => axes::quantities()
                .get(a.quantity)
                .map_or_else(String::new, |(n, _)| (*n).to_owned()),
            Kind::Burrau => "Burrau".to_owned(),
        };
        format!("builder {} × {}", axis(&self.axes[0]), axis(&self.axes[1]))
    }

    /// Queues the decoder-bug warning for the app to log, once per chart.
    pub fn note_warning(&mut self) {
        let text = self.domain.warning(&self.chart_name());
        if text != self.warned {
            self.warning.clone_from(&text);
            self.warned = text;
        }
    }

    /// Whether a Burrau axis asks the view to open around its `(m, n)`.
    pub fn around(&self) -> bool {
        self.axes
            .iter()
            .any(|a| a.kind == Kind::Burrau && a.neighbourhood == axes::Neighbourhood::Around)
    }

    /// The pair of coordinates and the home values of the chosen preset where it is a coordinate pair the draft still
    /// is, unedited.
    fn applied_pair(&self) -> Option<((usize, usize), crate::explore::manifold_view::PresetHome)> {
        let preset = self.presets.get(self.preset?).filter(|_| !self.edited)?;
        preset.home.whole.is_none().then_some(())?;
        let at = |a: &AxisDraft| a.q.iter().position(|v| *v != 0.0);
        let pair = (at(&preset.axes[0])?, at(&preset.axes[1])?);
        Some((pair, preset.reset_home()))
    }

    /// The basis edit Apply sends: each axis's direction at the length its axis had, so the zoom is kept; the reason
    /// where there is none to send: a refused draft, or a kind the engine's chart does not take.
    pub fn applied(&self) -> Result<SetField, String> {
        chart_preview::build(&self.engine(), self.around())?;
        if self.axes.iter().any(|a| a.kind != Kind::Latent) {
            return Err("the engine applies latent directions only".to_owned());
        }
        // Don't send a composed pair as its plain plane: the lowering of a latent pair takes no extension or hold, so
        // the plane applied would not be the chart the preview shows.
        if self.composition != chart_preview::Composition::default() {
            return Err("the engine applies latent directions only, plain".to_owned());
        }
        let Plane { q1, q2, .. } = self.plane();
        Ok(basis_edit((q1, q2)))
    }
}

/// Joins the window's sections and elements to `tree`, with `n` presets, again each frame (the presets come and go).
pub fn join_presets(tree: &mut ScopeTree, n: usize) {
    tree.remove_children(PRESETS_SECTION);
    for (id, label) in PRESET_IDS
        .iter()
        .zip(presets::PRESET_LABELS)
        .take(n.min(MAX_PRESETS))
    {
        tree.register(Some(PRESETS_SECTION), Scope::control(id, label));
    }
    for (id, label) in [(SAVE, "Save"), (DUPLICATE, "Duplicate"), (DELETE, "Delete")] {
        tree.register(Some(PRESETS_SECTION), Scope::control(id, label));
    }
}

/// Joins the window's sections and elements to `tree`, in order.
pub fn register(tree: &mut ScopeTree) {
    tree.register(Some(WINDOW), Scope::group(PRESETS_SECTION, "Presets"));
    join_presets(tree, builtin().len());
    for a in &AXIS_IDS {
        tree.register(Some(WINDOW), Scope::group(a.section, a.heading));
        for (id, (_, label)) in a.kinds.iter().zip(KINDS) {
            tree.register(Some(a.section), Scope::control(id, label));
        }
        tree.register(Some(a.section), Scope::control(a.time, "Time"));
        for (id, label) in a.components.iter().zip(AXES) {
            tree.register(Some(a.section), Scope::value(id, label, StepKind::Bounded));
        }
        tree.register(Some(a.section), Scope::control(a.normalise, "normalise"));
        tree.register(Some(a.section), Scope::control(a.quantity, "quantity"));
        for (id, label) in a.range.iter().zip(["range from", "range to"]) {
            tree.register(Some(a.section), Scope::value(id, label, StepKind::Bounded));
        }
        for (id, label) in a.euclid.iter().zip(["Euclid m", "Euclid n"]) {
            tree.register(Some(a.section), Scope::value(id, label, StepKind::Bounded));
        }
        tree.register(
            Some(a.section),
            Scope::control(a.neighbourhood, "neighbourhood"),
        );
    }
    composition::register(tree, WINDOW);
    tree.register(Some(WINDOW), Scope::group(APPLY_SECTION, "Revert · Apply"));
    tree.register(Some(APPLY_SECTION), Scope::control(REVERT, "Revert"));
    tree.register(Some(APPLY_SECTION), Scope::control(APPLY, "Apply"));
}

/// Enter on control `id`, as its click, against the chart `plane`; Apply pushes its edit to `edits`.
pub fn activate(id: &str, draft: &mut Draft, plane: &Plane, edits: &mut Vec<SetField>) {
    if let Some(i) = PRESET_IDS.iter().position(|p| *p == id) {
        draft.pick(i);
        return;
    }
    for (a, ids) in AXIS_IDS.iter().enumerate() {
        if id == ids.time {
            draft.time_click = Some(if a == 0 {
                engine::time_coordinate::Axis::Horizontal
            } else {
                engine::time_coordinate::Axis::Vertical
            });
            return;
        }
        if axes::activate(id, a, &mut draft.axes[a]) {
            draft.edited = true;
            return;
        }
    }
    if composition::activate(id, &mut draft.composition) {
        draft.edited = true;
        return;
    }
    match id {
        SAVE => draft.save(),
        DUPLICATE => draft.duplicate(),
        DELETE => draft.delete(),
        REVERT => draft.seed(plane),
        APPLY => match draft.applied() {
            Ok(edit) => {
                draft.note = None;
                draft.applied_home = draft.applied_pair();
                edits.push(edit);
            }
            Err(why) => draft.note = Some(why),
        },
        _ => {}
    }
}

/// The arrows on a value, in interaction mode, kept in its span.
pub fn adjust(adjust: &Adjust, draft: &mut Draft) {
    if composition::adjust(adjust, &mut draft.composition) {
        draft.edited = true;
        return;
    }
    for a in 0..2 {
        if axes::adjust(adjust, a, &mut draft.axes[a]) {
            draft.edited = true;
        }
    }
}

/// What the builder draws with: the chart, and the Explore figure's size.
pub struct View<'a> {
    /// The chart as it stands.
    pub plane: &'a Plane,
    /// The Explore figure's size: the aspect the quick render keeps.
    pub viewport: Vec2,
    /// The chart's time axis while it has one: Time is offered once, dimmed on the other axis.
    pub time_axis: Option<&'a crate::explore::time_mode::TimeAxis>,
}

/// The Time rows (§G7, "Each axis has a kind"): Time sits beside the kinds of either axis, once per chart, so on the axis
/// that is not the time axis it is dimmed with its reason beside it; the time axis's row reads range, warp and rows.
/// Time is not a kind of `Draft` (the four kinds map an axis into `z`; time picks when to read), so these are read-outs
/// of the held view.
fn time_rows(
    ui: &mut Ui,
    keys: &mut Keys<'_>,
    time: Option<&crate::explore::time_mode::TimeAxis>,
) -> Option<engine::time_coordinate::Axis> {
    use crate::explore::time_mode::builder_offer;
    use engine::time_coordinate::Axis;
    let mut clicked = None;
    for (i, (name, axis)) in [("H axis", Axis::Horizontal), ("V axis", Axis::Vertical)]
        .into_iter()
        .enumerate()
    {
        let offer = builder_offer(time, axis);
        ui.horizontal(|ui| {
            let selected = time.is_some_and(|t| t.time_on == axis);
            let button = ui.add_enabled(offer.enabled, egui::Button::selectable(selected, "Time"));
            keys.place(AXIS_IDS[i].time, &button);
            if button.clicked() {
                clicked = Some(axis);
            }
            ui.label(RichText::new(name).weak());
            if let Some(reason) = offer.reason {
                ui.label(RichText::new(reason).small().weak());
            }
        });
    }
    if let Some(t) = time {
        ui.label(RichText::new(t.builder_row()).monospace());
        ui.label(RichText::new(t.store_text(1920, 1)).monospace().weak());
    }
    clicked
}

/// Draws the window's content; its clicks act as Enter does, Apply's edit pushed to `edits`.
pub fn show(
    ui: &mut Ui,
    keys: &mut Keys<'_>,
    draft: &mut Draft,
    view: &View<'_>,
    edits: &mut Vec<SetField>,
) {
    let mut clicked: Vec<ScopeId> = Vec::new();
    let list = ui
        .scope(|ui| {
            ui.label(RichText::new("Presets").strong());
            for (i, p) in draft.presets.iter().enumerate().take(MAX_PRESETS) {
                let entry = ui.add(egui::Button::selectable(draft.preset == Some(i), &p.name));
                if entry.clicked() {
                    clicked.push(PRESET_IDS[i]);
                }
                keys.place(PRESET_IDS[i], &entry);
            }
            ui.horizontal(|ui| {
                for (id, label) in [(SAVE, "Save"), (DUPLICATE, "Duplicate"), (DELETE, "Delete")] {
                    let button = ui.button(label);
                    if button.clicked() {
                        clicked.push(id);
                    }
                    keys.place(id, &button);
                }
            });
        })
        .response;
    keys.place_rect(ui, PRESETS_SECTION, list.rect);
    ui.add_space(8.0);
    for a in 0..2 {
        if axes::show(ui, keys, a, &mut draft.axes[a], &mut clicked) {
            draft.edited = true;
        }
    }
    draft.time_click = time_rows(ui, keys, view.time_axis).or(draft.time_click.take());
    if composition::show(ui, keys, &mut draft.composition, &mut clicked) {
        draft.edited = true;
    }
    let engine = draft.engine();
    let around = draft.around();
    draft.domain.update(&engine, around);
    draft.note_warning();
    let one_d = draft.domain.built.as_ref().ok().and_then(|b| {
        let swept = match b.annotation()? {
            chart_preview::ChartAxis::Horizontal => chart_preview::ChartAxis::Vertical,
            chart_preview::ChartAxis::Vertical => chart_preview::ChartAxis::Horizontal,
        };
        Some((swept, quick_render::strip_size(b)?))
    });
    let size = one_d.map_or_else(|| quick_render::size(view.viewport), |(_, s)| s);
    draft.quick.update(ui.ctx(), &engine, around, size);
    ui.label(RichText::new("Domain").strong());
    let side = ((ui.available_width() - ui.spacing().item_spacing.x) / 2.0).max(16.0);
    let (row, _) = ui.allocate_exact_size(
        vec2(2.0 * side + ui.spacing().item_spacing.x, side),
        Sense::hover(),
    );
    let left = Rect::from_min_size(row.min, vec2(side, side));
    // The domain is the chart's own square; the quick render is the viewport's aspect, fitted in a cell the same size.
    let cell = Rect::from_min_size(pos2(row.max.x - side, row.min.y), vec2(side, side));
    let right = match one_d {
        Some(_) => cell,
        None => crate::stain::preview::fit(cell, view.viewport),
    };
    domain_preview::show(ui, left, &draft.domain);
    if let Some((swept, _)) = one_d {
        strip::show(ui, right, swept, draft.quick.texture(), draft.quick.cells());
    } else {
        ui.painter()
            .rect_filled(right, 0.0, ui.visuals().extreme_bg_color);
        if let Some(texture) = draft.quick.texture() {
            ui.painter().image(
                texture.id(),
                right,
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                egui::Color32::WHITE,
            );
        }
    }
    draft.previews = Some([left, right]);
    let boundary = draft.domain.boundary().unwrap_or_else(|| "—".to_owned());
    ui.add(egui::Label::new(RichText::new(format!("boundary  {boundary}")).monospace()).wrap());
    ui.label(
        RichText::new(format!("forbidden in view  {:.0}%", draft.domain.percent())).monospace(),
    );
    ui.add(
        egui::Label::new(RichText::new(composition::line(&draft.domain.why)).monospace()).wrap(),
    );
    let under = match one_d {
        Some(_) => quick_render::strip_label(),
        None => quick_render::label(),
    };
    ui.label(RichText::new(under).monospace().weak());
    if let Some(Ok(f)) = draft.domain.built.as_ref().ok().map(|b| b.family()) {
        let text = format!("{}  {} + {}", f.label, f.swept, f.frozen);
        ui.label(RichText::new(text).monospace().weak());
    }
    if let Err(why) = &draft.domain.built {
        if !why.is_empty() {
            note(ui, why);
        }
    }
    if let Some(why) = &draft.quick.refused {
        note(ui, why);
    }
    ui.separator();
    ui.label(
        RichText::new(footer::line(&draft.axes, draft.domain.built.as_ref().ok())).monospace(),
    );
    let apply = ui
        .scope(|ui| {
            ui.horizontal(|ui| {
                for (id, label) in [(REVERT, "Revert"), (APPLY, "Apply")] {
                    let button = ui.button(label);
                    if button.clicked() {
                        clicked.push(id);
                    }
                    keys.place(id, &button);
                }
            });
            if let Some(text) = &draft.note {
                note(ui, text);
            }
        })
        .response;
    keys.place_rect(ui, APPLY_SECTION, apply.rect);
    for id in clicked {
        activate(id, draft, view.plane, edits);
    }
}
