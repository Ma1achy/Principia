//! The resets and Home (render_gui_spec §G2, R-466): each of Slice centre, Tilt and Navigate has a "reset" at the right
//! of its heading, the last element of its sub-scope, returning that section, and only it, to the active chart preset's
//! own values ([`PRESET_HOMES`], REQ-GUI-224), never literal zero; Home does all three in one command, from the house
//! over the figure's top-right corner ([`home_button`]), the Home key and View › Home.
//!
//! Each section's values are read in the preset's coordinates, its axes `e_a`, `e_b` and the six dimensions off them,
//! tilted or not (K2): Slice centre's are `z₀`'s six coordinates off the axes; Navigate's are `z₀`'s two on them and the
//! scale `σ`; Tilt's are `τ₁`, `τ₂`, `γ`. They are disjoint, so each reset leaves the other two sections as they were
//! and the three in any order compose to Home. With no active preset (K3) everything is dimmed and does nothing.
//!
//! A command is its edits under one fresh history key ([`Out::fresh`](super::Out::fresh); K10), each through the lock's
//! rule for its kind ([`about_the_pin`]; K5). Navigate moves `z₀` before it scales, so its zoom turns about the pin as
//! every zoom does; Home moves `z₀` last, so it lands on the home view exactly, locked or not. A reset that is dimmed
//! sends nothing, and none switches the compass's mode (K12): the compass reads the new state in the next frame.
//!
//! On an active saved chart ([`Charted`]) the values are the saved view's: Slice centre's `z₀` off the saved plane,
//! Navigate's `z₀` in it and the scale, Tilt's the saved pair, so Home returns to the saved view bit for bit.

use eframe::egui::{self, pos2, vec2, Area, Button, Color32, Id, Order, Rect, Shape, Stroke, Ui};
use engine::contract::set_field::SetField;
use engine::contract::sim_config::{SimConfig, LATENT_DIM};

use super::saved::SavedChart;
use super::saved_tilt;
use super::{
    about_the_pin, add, basis_edit, frame_edit, z0_edit, PresetHome, View, PRESET_HOMES,
    RESET_NAVIGATE, RESET_SLICE_CENTRE, RESET_TILT, SECTION_TITLES,
};
use crate::keyboard::scopes::ScopeId;

/// How near a value is to its home value and still at it (K11): radians for the angles, octaves for the zoom.
pub const HOME_TOLERANCE: f64 = 1e-12;
/// What a section's reset reads (K6).
pub const RESET: &str = "reset";
/// The tooltip of a reset or Home dimmed at home (K11).
pub const ALREADY_HOME: &str = "already at the chart preset's values";
/// The tooltip of a reset or Home with no active preset (K3).
pub const NO_PRESET: &str = "no chart preset";
/// The Home button's name (K7).
pub const HOME_NAME: &str = "Home";
/// The Home button's tooltip (K7).
pub const HOME_TOOLTIP: &str = "Home: reset Slice centre, Tilt and Navigate (Home)";
/// The Home button's side, in points (K7).
pub const HOME_SIDE: f32 = 24.0;
/// The Home button's inset from the canvas's corner, in points (K7).
pub const HOME_INSET: f32 = 8.0;

/// A section with a reset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    /// `z₀`'s six coordinates off the preset's axes.
    SliceCentre,
    /// `τ₁`, `τ₂` and `γ`.
    Tilt,
    /// `z₀`'s two coordinates on the preset's axes, and the scale.
    Navigate,
}

/// The three sections, as Home does them.
pub const SECTIONS: [Section; 3] = [Section::SliceCentre, Section::Tilt, Section::Navigate];

impl Section {
    /// The section whose reset is scope `id`.
    pub fn of(id: &str) -> Option<Self> {
        SECTIONS.into_iter().find(|s| s.scope() == id)
    }

    /// Its reset's scope.
    pub fn scope(self) -> ScopeId {
        match self {
            Section::SliceCentre => RESET_SLICE_CENTRE,
            Section::Tilt => RESET_TILT,
            Section::Navigate => RESET_NAVIGATE,
        }
    }

    /// Its heading.
    pub fn title(self) -> &'static str {
        match self {
            Section::SliceCentre => SECTION_TITLES[2],
            Section::Tilt => SECTION_TITLES[3],
            Section::Navigate => SECTION_TITLES[1],
        }
    }

    /// Its reset's tooltip, the command's name and its values (K6, K9).
    pub fn tooltip(self) -> &'static str {
        match self {
            Section::SliceCentre => "Reset Slice centre to the chart preset's base point",
            Section::Tilt => "Reset Tilt: τ₁, τ₂ and γ to 0",
            Section::Navigate => "Reset Navigate to the chart preset's centre and window",
        }
    }
}

/// Whether `value` is at `home` (K11).
pub fn at(value: f64, home: f64) -> bool {
    (value - home).abs() <= HOME_TOLERANCE
}

/// A chart with the home values its resets read: an active saved chart's, or, with none, the preset's that holds it.
#[derive(Clone, Copy, Debug)]
pub struct Charted<'a> {
    /// The state.
    pub sim: &'a SimConfig,
    /// The active saved chart.
    pub saved: Option<&'a SavedChart>,
}

impl<'a> From<&'a SimConfig> for Charted<'a> {
    fn from(sim: &'a SimConfig) -> Self {
        Self { sim, saved: None }
    }
}

/// The chart read in its active preset's coordinates, or a saved chart's.
struct Active<'a> {
    view: View,
    home: PresetHome,
    saved: Option<&'a SavedChart>,
}

impl<'a> Active<'a> {
    /// The chart, if a preset holds it (K3) or it is a saved one.
    fn of(at: Charted<'a>) -> Option<Self> {
        let view = View::read(at.sim);
        let home = match at.saved {
            Some(chart) => chart.home(),
            None => PRESET_HOMES[view.preset?],
        };
        Some(Self {
            view,
            home,
            saved: at.saved,
        })
    }

    /// `z₀` less the saved chart's, in its plane and off it.
    fn moved(&self, chart: &SavedChart, sim: &SimConfig) -> (super::Latent, super::Latent) {
        chart.split(&add(&sim.plane.z0, -1.0, &chart.plane.z0))
    }

    /// Whether `section`'s values are at `chart`'s.
    fn at_saved(&self, chart: &SavedChart, sim: &SimConfig, section: Section) -> bool {
        let still = |d: super::Latent| d.into_iter().all(|v| at(v, 0.0));
        let (along, off) = self.moved(chart, sim);
        match section {
            Section::SliceCentre => still(off),
            Section::Tilt => {
                let home = chart.view();
                if chart.tilted() {
                    let now = saved_tilt::angles(sim);
                    return [now.tau1, now.tau2]
                        .into_iter()
                        .all(|degrees| at(degrees.to_radians(), 0.0));
                }
                [
                    (self.view.tau1, home.tau1),
                    (self.view.tau2, home.tau2),
                    (self.view.gamma, home.gamma),
                ]
                .into_iter()
                .all(|(angle, home)| at(angle, home))
            }
            Section::Navigate if chart.tilted() => {
                let k = saved_tilt::zoom(chart, sim).unwrap_or(1.0);
                still(along) && at(engine::exact::log2(k), 0.0)
            }
            Section::Navigate => {
                still(along)
                    && at(
                        engine::exact::log2(self.home.window) + self.view.zoom(),
                        0.0,
                    )
            }
        }
    }

    /// The edits of `section`'s reset to `chart`'s values, before the lock's rule.
    fn saved_edits(&self, chart: &SavedChart, sim: &SimConfig, section: Section) -> Vec<SetField> {
        let (along, off) = self.moved(chart, sim);
        let pair = (chart.plane.q1, chart.plane.q2);
        match section {
            Section::SliceCentre => vec![z0_edit(add(&chart.plane.z0, 1.0, &along))],
            Section::Tilt if chart.tilted() => saved_tilt::reset(chart, sim).into_iter().collect(),
            Section::Navigate if chart.tilted() => {
                let unzoomed = saved_tilt::unzoom(chart, sim);
                let mut edits = vec![z0_edit(add(&chart.plane.z0, 1.0, &off))];
                edits.extend(unzoomed);
                edits
            }
            Section::Tilt => {
                let k = self.view.scale / self.home.window;
                vec![basis_edit((pair.0.map(|v| v * k), pair.1.map(|v| v * k)))]
            }
            Section::Navigate => {
                let basis = if self.at_saved(chart, sim, Section::Tilt) {
                    pair
                } else {
                    let View {
                        tau1, tau2, gamma, ..
                    } = self.view;
                    self.basis(self.home.window, (tau1, tau2, gamma))
                };
                vec![z0_edit(add(&chart.plane.z0, 1.0, &off)), basis_edit(basis)]
            }
        }
    }

    /// `view` with its angles and scale replaced: the basis of a reset.
    fn basis(&self, scale: f64, angles: (f64, f64, f64)) -> (super::Latent, super::Latent) {
        let (tau1, tau2, gamma) = angles;
        View {
            scale,
            tau1,
            tau2,
            gamma,
            ..self.view
        }
        .basis()
    }

    /// Whether `section`'s values are at their home values.
    fn at_home(&self, sim: &SimConfig, section: Section) -> bool {
        if let Some(chart) = self.saved {
            return self.at_saved(chart, sim, section);
        }
        let View { a, b, .. } = self.view;
        let z0 = &sim.plane.z0;
        match section {
            Section::SliceCentre => (0..LATENT_DIM)
                .filter(|i| *i != a && *i != b)
                .all(|i| at(z0[i], self.home.base[i])),
            Section::Tilt => [self.view.tau1, self.view.tau2, self.view.gamma]
                .into_iter()
                .all(|angle| at(angle, 0.0)),
            Section::Navigate => {
                let (u, v) = self.home.centre(a, b);
                at(z0[a], u) && at(z0[b], v) && at(self.view.zoom_row(), 0.0)
            }
        }
    }

    /// The edits of `section`'s reset, before the lock's rule.
    fn edits(&self, sim: &SimConfig, section: Section) -> Vec<SetField> {
        if let Some(chart) = self.saved {
            return self.saved_edits(chart, sim, section);
        }
        let View { a, b, .. } = self.view;
        let mut z0 = sim.plane.z0;
        match section {
            Section::SliceCentre => {
                for i in (0..LATENT_DIM).filter(|i| *i != a && *i != b) {
                    z0[i] = self.home.base[i];
                }
                vec![z0_edit(z0)]
            }
            Section::Tilt => vec![basis_edit(self.basis(self.view.scale, (0.0, 0.0, 0.0)))],
            Section::Navigate => {
                (z0[a], z0[b]) = self.home.centre(a, b);
                let angles = (self.view.tau1, self.view.tau2, self.view.gamma);
                vec![
                    z0_edit(z0),
                    basis_edit(self.basis(self.home.window, angles)),
                ]
            }
        }
    }
}

/// Whether `section`'s reset is live: a preset or a saved chart is active and the section is off its home values.
pub fn enabled<'a>(at: impl Into<Charted<'a>>, section: Section) -> bool {
    let at = at.into();
    Active::of(at).is_some_and(|active| !active.at_home(at.sim, section))
}

/// Whether Home is live: any section's reset is.
pub fn home_enabled<'a>(at: impl Into<Charted<'a>>) -> bool {
    let at = at.into();
    SECTIONS.into_iter().any(|section| enabled(at, section))
}

/// Why a reset or Home is dimmed, for its tooltip.
pub fn dimmed_because<'a>(at: impl Into<Charted<'a>>) -> &'static str {
    if Active::of(at.into()).is_some() {
        ALREADY_HOME
    } else {
        NO_PRESET
    }
}

/// `section`'s reset, through the lock's rule: nothing while it is dimmed.
pub fn command<'a>(at: impl Into<Charted<'a>>, section: Section) -> Vec<SetField> {
    let at = at.into();
    let sim = at.sim;
    match Active::of(at) {
        Some(active) if !active.at_home(sim, section) => {
            let edits = about_the_pin(active.edits(sim, section), sim);
            super::agreeing_in(edits, sim, active.saved.filter(|c| c.tilted()))
        }
        _ => Vec::new(),
    }
}

/// Home, through the lock's rule, its edit of `z₀` last, so it lands on the home view exactly (K5): nothing while it is
/// dimmed.
pub fn home<'a>(at: impl Into<Charted<'a>>) -> Vec<SetField> {
    let at = at.into();
    let sim = at.sim;
    match Active::of(at).filter(|_| home_enabled(at)) {
        Some(active) => {
            let tilting = active.saved.filter(|c| c.tilted());
            let basis = match active.saved {
                Some(chart) => (chart.plane.q1, chart.plane.q2),
                None => active.basis(active.home.window, (0.0, 0.0, 0.0)),
            };
            // A chart saved at a tilt is home at its own angles 0, in its frame.
            let basis_edit = match tilting {
                Some(chart) => {
                    frame_edit(saved_tilt::own_frame(chart, sim.slice.frame), Some(basis))
                }
                None => basis_edit(basis),
            };
            let edits = about_the_pin(vec![basis_edit, z0_edit(active.home.base)], sim);
            super::agreeing_in(edits, sim, tilting)
        }
        None => Vec::new(),
    }
}

/// Where the Home button goes on `shown`, the canvas as it shows: its top-right corner, inset (K7; §G2).
pub fn home_rect(shown: Rect) -> Rect {
    Rect::from_min_size(
        pos2(
            shown.max.x - HOME_INSET - HOME_SIDE,
            shown.min.y + HOME_INSET,
        ),
        vec2(HOME_SIDE, HOME_SIDE),
    )
}

/// The house in `rect`: a roof over a square, in egui's strokes, no font glyph (K7).
pub fn house(rect: Rect, colour: Color32) -> [Shape; 2] {
    let c = rect.center();
    let stroke = Stroke::new(1.5, colour);
    let at = |x: f32, y: f32| c + vec2(x, y);
    [
        Shape::line(vec![at(-7.0, 0.0), at(0.0, -7.0), at(7.0, 0.0)], stroke),
        Shape::line(
            vec![at(-5.0, -1.0), at(-5.0, 6.0), at(5.0, 6.0), at(5.0, -1.0)],
            stroke,
        ),
    ]
}

/// Draws the Home button over the figure, on `shown`, what shows of the canvas: on a layer above the figure's, which
/// takes the pointer, so a click on it, dimmed or not, is none on the figure (K7). That layer is above the windows' and
/// the console's too, so the app draws it only where none reaches it (R-463 K2, R-461; applied per R-369). Returns
/// whether it was clicked.
pub fn home_button<'a>(ctx: &egui::Context, shown: Rect, at: impl Into<Charted<'a>>) -> bool {
    let at = at.into();
    let rect = home_rect(shown);
    if !shown.contains_rect(rect) {
        return false;
    }
    let live = home_enabled(at);
    Area::new(Id::new("home button"))
        .order(Order::Foreground)
        .fixed_pos(rect.min)
        .constrain(false)
        .fade_in(false)
        .show(ctx, |ui: &mut Ui| {
            // Takes the press a dimmed button leaves, so it never reaches the figure under it.
            let _ = ui.interact(rect, Id::new("home button cover"), egui::Sense::click());
            ui.add_enabled_ui(live, |ui| {
                ui.spacing_mut().button_padding = vec2(0.0, 0.0);
                let button = ui
                    .add(Button::new("").min_size(rect.size()))
                    .on_hover_text(HOME_TOOLTIP)
                    .on_disabled_hover_text(dimmed_because(at));
                button.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, live, HOME_NAME)
                });
                let colour = ui.style().interact(&button).text_color();
                ui.painter().extend(house(button.rect, colour));
                button.clicked()
            })
            .inner
        })
        .inner
}
