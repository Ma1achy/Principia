//! The lines over the figure (principia_lines.md): the chart grid, the contour sets and the axes, all drawn by the line
//! engine from its style library. The grid is the contours of the chart's own axes at round values, in the Grid style;
//! a contour set is marching squares on its expression over the field's samples, in the style it names; the axes are
//! ticks and labels round the figure ([`render::lines::axes`]).
//!
//! The ink reads the figure under a line from the quad's outcome colours, the one picture the CPU holds; a stain graph
//! that colours the figure further is not read, so on one the ink follows the outcome palette. Nothing here touches
//! the sim key: a line setting is display only.

use std::cell::RefCell;
use std::sync::Arc;

use eframe::egui::{self, Color32, FontId, Mesh, Pos2, Rect, Vec2};
use engine::render::colour::space::linear_to_srgb;
use engine::render::lines::axes::{
    build as build_axes, major_values, AxesDrawing, Preset, Scale, TickText,
};
use engine::render::lines::contour::{extract, set_levels, Grid};
use engine::render::lines::draw::{build, Drawing, Request, Text};
use engine::render::lines::expr::Expr;
use engine::render::lines::ink::{to_linear, Func, Linear};
use engine::render::lines::model::{
    Axes, ContourSet, Ink, Levels, Library, LineRef, ReadAt, DASHED_SECONDARY, GRID, SCREEN_CONTOUR,
};
use engine::render::lines::polyline::{Polyline, Pt};

use crate::explore::axis_labels::Axis;
use crate::explore::contours::{over_picture, Contours, HeldRanges};
use crate::side::{FigureGround, FigurePlane, FigureScalars};

/// The Grid preset's step, in the axis's own units: the mock-up's.
pub const GRID_STEP: f64 = 0.1;

/// The least spacing of two grid lines, points: a grid finer than this steps up to the next round value, so a zoomed
/// out view is not a solid wash.
pub const GRID_MIN_PX: f64 = 12.0;

/// The most grid lines either way: a guard against a degenerate window.
const MAX_LINES: usize = 200;

/// The line system's settings as the app holds them: display only, and none of the sim key.
#[derive(Debug)]
pub struct LinesState {
    /// Every line, the axes included, shown or hidden.
    pub visible: bool,
    pub library: Library,
    pub sets: Vec<ContourSet>,
    pub preset: Preset,
    pub axes: Axes,
    /// The free-fall plane's landmarks ([`crate::explore::landmarks`]), shown or hidden; they draw on that chart only.
    pub landmarks: bool,
    /// The free-fall plane's equator `η = 0`, shown or hidden; it draws on that chart only.
    pub equator: bool,
    /// The symmetry filter ([`crate::explore::symmetry_overlay`]): each symmetry pair drawn once. Set to the chart's
    /// default ([`engine::chart_authoring::symmetry::opens_on`]) whenever the chart changes ([`LinesState::follow_chart`]).
    pub symmetry: bool,
    /// The chart the filter's state belongs to.
    pub symmetry_chart: Following,
    /// The filter's last mask and the last chart's menu entry.
    pub symmetry_mask: crate::explore::symmetry_overlay::Cache,
    /// The saved points of interest: their stars and similar-systems contours join the lines.
    pub points: crate::explore::points::PointsState,
    /// The sets of the starting state, evaluated on the chart's decode.
    contours: RefCell<Contours>,
    cache: RefCell<Option<Cached>>,
    strokes: RefCell<Option<Strokes>>,
    /// How often the strokes were built.
    #[cfg(test)]
    built: std::cell::Cell<usize>,
}

/// What the strokes over the figure are drawn from.
#[derive(Debug, PartialEq)]
struct Under {
    requests: Vec<Request>,
    clip: Rect,
    span: [f64; 4],
    /// The figure's colours, where a line's ink reads them. Don't hold them for fixed ink: every refinement of the
    /// picture would then build the strokes again.
    ground: Option<FigureGround>,
    /// The text's size on the screen depends on it.
    pixels_per_point: f32,
}

/// The strokes and labels over the figure as last built: a still view paints them again. The lines have a vertex about
/// every point of the figure, so building them is most of a frame.
#[derive(Debug)]
struct Strokes {
    under: Under,
    meshes: Vec<Arc<Mesh>>,
    labels: Vec<Text>,
}

/// The contours of every set at the playhead, as last extracted, and the ranges their levels are held to.
#[derive(Debug)]
struct Cached {
    id: u64,
    key: String,
    sets: Vec<Vec<Contour>>,
    held: HeldRanges,
}

/// One contour line: its level and its points in the field's sample units.
#[derive(Clone, Debug)]
pub(crate) struct Contour {
    pub(crate) level: f64,
    pub(crate) points: Vec<Pt>,
    pub(crate) closed: bool,
}

/// What the Overlays ▾ menu asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    /// Show or hide every line.
    All,
    /// Show or hide contour set `i`.
    Set(usize),
    /// Draw or drop the contours of this registered primitive.
    Primitive(&'static str),
    /// The axes' setting.
    Axes(Preset),
    /// Show or hide the free-fall plane's landmarks.
    Landmarks,
    /// Show or hide the free-fall plane's equator.
    Equator,
    /// Turn the symmetry filter on or off.
    Symmetry,
}

/// Which chart the symmetry filter's state belongs to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Following {
    /// No chart yet: the first one seen sets the chart's default.
    #[default]
    Unseen,
    /// Set from outside (a capture's flag): the first chart seen keeps it.
    Held,
    /// The outcome preset of the chart the state is for, `None` for a chart that is no preset.
    Chart(Option<engine::outcome_presets::Preset>),
}

/// The contour sets a new view has: the energy of the starting state, labelled, and the starting closest-pair distance, dashed.
pub fn default_sets() -> Vec<ContourSet> {
    let mut energy = LineRef::named(SCREEN_CONTOUR);
    let mut label = Library::default().styles[SCREEN_CONTOUR].label.clone();
    label.prefix = "E ".to_owned();
    energy.overrides.label = Some(label);
    vec![
        ContourSet {
            name: "Energy E".to_owned(),
            visible: true,
            expr: "E".to_owned(),
            read_at: ReadAt::StartingState,
            levels: Levels::List(vec![-0.235, -0.225, -0.215, -0.205, -0.198]),
            log_spacing: false,
            follow_view: false,
            line: energy,
        },
        ContourSet {
            name: "Closest pair".to_owned(),
            visible: true,
            expr: "min(r12, r13, r23)".to_owned(),
            read_at: ReadAt::StartingState,
            levels: Levels::Count(4),
            log_spacing: false,
            follow_view: false,
            line: LineRef::named(DASHED_SECONDARY),
        },
    ]
}

/// The registered primitive `name` as an expression names it.
fn primitive_expr(name: &str) -> String {
    format!("[{name}]")
}

/// The contours of the registered primitive `name`: five lines, each labelled with the name.
pub fn primitive_set(name: &str) -> ContourSet {
    let mut line = LineRef::named(SCREEN_CONTOUR);
    let mut label = Library::default().styles[SCREEN_CONTOUR].label.clone();
    label.prefix = format!("{name} ");
    line.overrides.label = Some(label);
    ContourSet {
        name: name.to_owned(),
        visible: true,
        expr: primitive_expr(name),
        read_at: ReadAt::StartingState,
        levels: Levels::Middle(5),
        log_spacing: false,
        follow_view: false,
        line,
    }
}

/// The energy set as one of the mock-up's ink and label boards draws it: `plain` (white, no outline, no halo),
/// `outline` (outline and halo), `smart` (the outline and halo in smart ink), with its labels `on` the line or
/// `above` it. The names are the board images'.
pub fn energy_variant(name: &str) -> Option<ContourSet> {
    use engine::render::lines::model::{Ink, OutlineChoice, Position, SmartMode};
    let mut set = default_sets().remove(0);
    let mut label = set.line.overrides.label.take()?;
    label.position = Position::OnLine;
    label.gap_under_label = false;
    match name {
        "outline" => {}
        "smart" => {
            set.line.overrides.ink = Some(Ink::Smart {
                radius: 6.0,
                hysteresis: 0.25,
                mode: SmartMode::LightDark,
            });
        }
        "plain" | "lab-on" | "lab-above" => {
            set.line.overrides.outline = Some(OutlineChoice::Off);
            label.halo = None;
            if name == "lab-above" {
                label.position = Position::Above;
                label.offset_px = 11.0;
            }
        }
        _ => return None,
    }
    set.line.overrides.label = Some(label);
    Some(set)
}

impl LinesState {
    /// The state a capture asks for: `lines` is `none` (no contour set, no landmarks, no equator), or one of
    /// [`energy_variant`]'s names for the energy set alone, or a registered primitive's in brackets, `[Q]`; `axes` is
    /// `off` or a [`Preset`]'s name. Nothing given is the app's own start.
    pub fn from_flags(lines: Option<&str>, axes: Option<&str>) -> Result<Self, String> {
        let mut state = Self::default();
        match lines {
            None => {}
            // Nothing drawn over the figure but the axes: the free-fall plane's landmarks and equator go with the sets.
            Some("none") => {
                state.sets.clear();
                state.landmarks = false;
                state.equator = false;
            }
            Some(name) if name.starts_with('[') => {
                let known = engine::contours::primitives().find(|p| primitive_expr(p) == name);
                let known = known.ok_or_else(|| format!("--lines: no primitive {name}"))?;
                state.sets = vec![primitive_set(known)];
            }
            Some(name) => {
                state.sets = vec![energy_variant(name).ok_or_else(|| {
                    format!(
                        "--lines is none, plain, outline, smart, lab-on, lab-above or a [primitive], not `{name}`"
                    )
                })?];
            }
        }
        match axes {
            None => {}
            Some("off") => {
                state.axes.bottom = engine::render::lines::model::Side::Off;
                state.axes.left = engine::render::lines::model::Side::Off;
                state.axes.labels.on = [false; 4];
                state.axes.ends_only = false;
                state.axes.frame = None;
            }
            Some(name) => {
                let preset = Preset::parse(name).ok_or_else(|| {
                    format!("--axes is off or one of sparse, default, dense, stride, four, across, inside, ends, not `{name}`")
                })?;
                state.set_axes(preset);
            }
        }
        Ok(state)
    }
}

impl Default for LinesState {
    fn default() -> Self {
        Self {
            visible: true,
            library: Library::default(),
            sets: default_sets(),
            preset: Preset::Screen,
            axes: Axes::preset(Preset::Screen),
            landmarks: true,
            equator: true,
            symmetry: false,
            symmetry_chart: Following::Unseen,
            symmetry_mask: Default::default(),
            points: crate::explore::points::PointsState::default(),
            contours: RefCell::default(),
            cache: RefCell::new(None),
            strokes: RefCell::default(),
            #[cfg(test)]
            built: Default::default(),
        }
    }
}

impl LinesState {
    /// The state with the axes at `preset`.
    pub fn with_axes(mut self, preset: Preset) -> Self {
        self.set_axes(preset);
        self
    }

    pub fn set_axes(&mut self, preset: Preset) {
        self.preset = preset;
        self.axes = Axes::preset(preset);
    }

    /// Whether a line shown reads the records at the playhead.
    pub fn reads_playhead(&self) -> bool {
        self.visible
            && self
                .sets
                .iter()
                .any(|s| s.visible && s.read_at == ReadAt::Playhead)
    }

    /// Whether a contour set's lines are still being evaluated for the view shown.
    pub fn busy(&self) -> bool {
        self.contours.borrow().busy()
    }

    /// Where the contours of the registered primitive `name` are among the sets, if they are drawn.
    fn primitive_at(&self, name: &str) -> Option<usize> {
        let expr = primitive_expr(name);
        self.sets.iter().position(|s| s.expr == expr)
    }

    /// Whether the contours of the registered primitive `name` are drawn.
    pub fn draws_primitive(&self, name: &str) -> bool {
        self.primitive_at(name).is_some()
    }

    /// The contour sets that are no primitive's, each with its place among all of them.
    pub fn own_sets(&self) -> impl Iterator<Item = (usize, &ContourSet)> {
        let primitive = |s: &ContourSet| s.expr == primitive_expr(&s.name);
        self.sets
            .iter()
            .enumerate()
            .filter(move |(_, s)| !primitive(s))
    }

    /// Applies what the menu asked for.
    pub fn apply(&mut self, act: &Act) {
        match act {
            Act::All => self.visible = !self.visible,
            // Don't flip a primitive's set: the menu draws no row here for it, and its own would stay ticked, no lines
            // drawn.
            Act::Set(i) if self.own_sets().any(|(k, _)| k == *i) => {
                self.sets[*i].visible = !self.sets[*i].visible;
            }
            Act::Set(_) => {}
            Act::Primitive(name) => match self.primitive_at(name) {
                Some(i) => {
                    self.sets.remove(i);
                }
                None => self.sets.push(primitive_set(name)),
            },
            Act::Axes(p) => self.set_axes(*p),
            Act::Landmarks => self.landmarks = !self.landmarks,
            Act::Equator => self.equator = !self.equator,
            Act::Symmetry => self.symmetry = !self.symmetry,
        }
    }

    /// Follows `sim`'s chart: where it is another chart than the filter's state is for, the filter takes that chart's
    /// default, `opens_on`, so a paper-frame preset opens with it on and any other chart with it off. A pan, a zoom,
    /// the free-fall plane's masses or a held `L_z` on a Burrau chart keep it. Every chart that is no preset reads as one chart: an edit
    /// from a preset to no preset takes the default, one edited chart to another keeps the state.
    pub fn follow_chart(
        &mut self,
        sim: &engine::contract::sim_config::SimConfig,
        opens_on: impl Fn(&engine::contract::sim_config::SimConfig) -> bool,
    ) {
        let now = Following::Chart(engine::outcome_presets::Preset::of(sim));
        match self.symmetry_chart {
            Following::Held => self.symmetry_chart = now,
            was if was == now => {}
            _ => {
                self.symmetry = opens_on(sim);
                self.symmetry_chart = now;
            }
        }
    }

    /// Whether the filter paints on `sim`: on, and the chart has a pair in view. A filter left on across a chart
    /// with none paints nothing there, so a greyed "no duplicates" entry never sits over a blanked cell.
    pub fn symmetry_painted(&self, sim: &engine::contract::sim_config::SimConfig) -> bool {
        self.symmetry
            && matches!(
                self.symmetry_mask.entry(sim),
                Some(crate::explore::symmetry_overlay::Entry::Live(_))
            )
    }

    /// The all-lines count: the contour sets shown, the grid if on, and the axes if they draw ticks.
    pub fn count(&self, grid: bool) -> usize {
        if !self.visible {
            return 0;
        }
        self.sets.iter().filter(|s| s.visible).count()
            + usize::from(grid)
            + usize::from(!self.axes.ends_only)
    }
}

/// The multiples of `step` within `[low, high]`, ascending.
fn grid_values(low: f64, high: f64, step: f64) -> Vec<f64> {
    let (lo, hi) = (low.min(high), low.max(high));
    let first = libm::ceil(lo / step - 1e-9) as i64;
    let last = libm::floor(hi / step + 1e-9) as i64;
    (first..=last)
        .take(MAX_LINES)
        .map(|k| k as f64 * step)
        .collect()
}

/// The lines of the grid over `clip`: one per multiple of the step on each axis, the horizontal axis's first, a
/// vertical line drawn bottom to top and a horizontal one left to right. The step is [`GRID_STEP`], stepped up to a
/// round value where it would be closer than [`GRID_MIN_PX`].
pub fn grid_requests(library: &Library, axes: &[Axis; 2], clip: Rect) -> Vec<Request> {
    let Some(style) = library.resolve(&LineRef::named(GRID)) else {
        return Vec::new();
    };
    let sizes = [f64::from(clip.width()), f64::from(clip.height())];
    let mut out = Vec::new();
    for (k, axis) in axes.iter().enumerate() {
        let span = axis.high - axis.low;
        if !span.is_finite() || span == 0.0 || sizes[k] <= 0.0 {
            continue;
        }
        let step = GRID_STEP.max(engine::render::lines::axes::nice_step(
            span.abs() * GRID_MIN_PX / sizes[k],
        ));
        for v in grid_values(axis.low, axis.high, step) {
            let f = (v - axis.low) / span;
            let points: Vec<Pt> = if k == 0 {
                let x = f64::from(clip.min.x) + f * sizes[0];
                vec![[x, f64::from(clip.max.y)], [x, f64::from(clip.min.y)]]
            } else {
                let y = f64::from(clip.max.y) - f * sizes[1];
                vec![[f64::from(clip.min.x), y], [f64::from(clip.max.x), y]]
            };
            out.push(Request {
                line: Polyline::open(points),
                style: style.clone(),
                label: None,
                text: None,
            });
        }
    }
    out
}

/// The contours of every set read at the playhead, over `scalars`, `held[k]` the range set `k`'s levels are held to: one
/// list of lines per set, a hidden or unreadable set's empty.
pub(crate) fn extract_sets(
    sets: &[ContourSet],
    scalars: &FigureScalars,
    held: &mut [Option<[f64; 2]>],
) -> Vec<Vec<Contour>> {
    let names: Vec<&str> = scalars.names.clone();
    let [w, h] = scalars.size;
    sets.iter()
        .zip(held)
        .map(|(set, held)| {
            if !set.visible || set.read_at != ReadAt::Playhead {
                return Vec::new();
            }
            let Ok(expr) = Expr::parse(&set.expr, &names) else {
                return Vec::new();
            };
            let mut vars = vec![0.0; names.len()];
            let values = (0..w * h)
                .map(|i| {
                    for (v, column) in vars.iter_mut().zip(scalars.columns.iter()) {
                        *v = column[i];
                    }
                    expr.eval(&vars)
                })
                .collect();
            let grid = Grid {
                size: [w, h],
                values,
            };
            let Some(range) = grid.range() else {
                return Vec::new();
            };
            set_levels(set, &grid, range, held)
                .into_iter()
                .flat_map(|level| {
                    extract(&grid, level)
                        .into_iter()
                        .map(move |(points, closed)| Contour {
                            level,
                            points,
                            closed,
                        })
                })
                .collect()
        })
        .collect()
}

/// The screen point of the field's sample position `p` (sample units, row 0 the bottom): the quad's rectangle in the
/// figure's `(s, t)`, then the figure's span over `clip`.
pub(crate) fn to_screen(p: Pt, scalars: &FigureScalars, clip: Rect, span: [f64; 4]) -> Pt {
    let [s0, t0, s1, t1] = scalars.rect;
    let [w, h] = scalars.size;
    let s = s0 + (p[0] + 0.5) / w as f64 * (s1 - s0);
    let t = t0 + (p[1] + 0.5) / h as f64 * (t1 - t0);
    let fx = (s - span[0]) / (span[2] - span[0]);
    let fy = (t - span[1]) / (span[3] - span[1]);
    [
        f64::from(clip.min.x) + fx * f64::from(clip.width()),
        f64::from(clip.max.y) - fy * f64::from(clip.height()),
    ]
}

/// The linear colour of the figure at the screen point `p`: the quad's outcome colour where the quad is, the canvas
/// background elsewhere. `span` is the field shown, `[s₀, t₀, s₁, t₁]`, over `clip`.
pub fn ground_at(ground: &FigureGround, clip: Rect, span: [f64; 4], p: Pt) -> Linear {
    let fx = (p[0] - f64::from(clip.min.x)) / f64::from(clip.width());
    let fy = (p[1] - f64::from(clip.min.y)) / f64::from(clip.height());
    let view = [
        span[0] + fx * (span[2] - span[0]),
        span[1] + (1.0 - fy) * (span[3] - span[1]),
    ];
    to_linear(ground.at(view))
}

fn srgb8(linear: Linear) -> [u8; 3] {
    linear.map(|v| (linear_to_srgb(v.clamp(0.0, 1.0)) * 255.0 + 0.5) as u8)
}

fn colour(linear: Linear, opacity: f64) -> Color32 {
    let [r, g, b] = srgb8(linear);
    Color32::from_rgba_unmultiplied(r, g, b, (opacity.clamp(0.0, 1.0) * 255.0 + 0.5) as u8)
}

/// The drawing's meshes as egui's, in draw order.
pub fn meshes(drawing: &Drawing) -> Vec<Mesh> {
    drawing
        .items
        .iter()
        .map(|item| {
            let c = colour(item.colour, item.opacity);
            let mut mesh = Mesh::default();
            for v in &item.mesh.vertices {
                mesh.colored_vertex(Pos2::new(v[0] as f32, v[1] as f32), c);
            }
            for t in &item.mesh.triangles {
                mesh.add_triangle(t[0], t[1], t[2]);
            }
            mesh
        })
        .collect()
}

/// Text at `at` in `colour`, turned by `angle` about its box's centre `centre`, over a halo of `halo`'s width where
/// there is one: the halo is the text drawn eight times round the point.
fn paint_text(
    painter: &egui::Painter,
    text: &str,
    font: FontId,
    centre: Pos2,
    angle: f32,
    colour_of: (Color32, Option<(Color32, f32)>),
) {
    let galley_of = |c: Color32| painter.layout_no_wrap(text.to_owned(), font.clone(), c);
    let size = galley_of(Color32::WHITE).size();
    let (cos, sin) = (
        libm::cos(f64::from(angle)) as f32,
        libm::sin(f64::from(angle)) as f32,
    );
    // The text turns about its top left corner: put that corner where the box's rotated corner is.
    let half = size / 2.0;
    let corner = Pos2::new(
        centre.x - (half.x * cos - half.y * sin),
        centre.y - (half.x * sin + half.y * cos),
    );
    let draw = |at: Pos2, c: Color32| {
        painter.add(
            egui::epaint::TextShape::new(at, galley_of(c), c)
                .with_angle(angle)
                .with_override_text_color(c),
        );
    };
    if let Some((halo, width)) = colour_of.1 {
        for k in 0..8 {
            let a = f64::from(k) * core::f64::consts::TAU / 8.0;
            draw(
                corner + Vec2::new(width * libm::cos(a) as f32, width * libm::sin(a) as f32),
                halo,
            );
        }
    }
    draw(corner, colour_of.0);
}

/// Draws `meshes` and then the placed `labels` with `painter`.
fn paint_strokes(painter: &egui::Painter, meshes: &[Arc<Mesh>], labels: &[Text]) {
    for mesh in meshes {
        painter.add(Arc::clone(mesh));
    }
    for text in labels {
        let p = &text.placed;
        paint_text(
            painter,
            &p.text,
            FontId::proportional(text.size as f32),
            Pos2::new(p.centre[0] as f32, p.centre[1] as f32),
            p.angle as f32,
            (
                colour(text.colour, 1.0),
                text.halo.map(|(c, w)| (colour(c, 1.0), w as f32)),
            ),
        );
    }
}

/// The text size and font the labels are measured in.
fn measure_with(painter: &egui::Painter) -> impl Fn(&str, f64) -> [f64; 2] + '_ {
    move |text, size| {
        let s = painter
            .layout_no_wrap(
                text.to_owned(),
                FontId::proportional(size as f32),
                Color32::WHITE,
            )
            .size();
        [f64::from(s.x), f64::from(s.y)]
    }
}

/// The parts of `request` on the figure `clip` or within its size of it. A zoom draws the last view's contours in the
/// new one until the field lands; don't build them whole: a jump of 20 octaves makes one 10⁸ px long, with a label every
/// few hundred. The room round the figure keeps a line that ends just off it whole, so its dashes and labels stay.
fn near(request: Request, clip: Rect) -> impl Iterator<Item = Request> {
    let (low, high) = (clip.min - clip.size(), clip.max + clip.size());
    let r = [low.x, low.y, high.x, high.y].map(f64::from);
    let Request {
        line,
        style,
        label,
        text,
    } = request;
    line.within(r).into_iter().map(move |line| Request {
        line,
        style: style.clone(),
        label,
        text: text.clone(),
    })
}

/// The grid and the contour sets over the figure `clip`, which shows `span` of the field: over `ground`, a set of the
/// starting state on `plane`'s decode and one at the playhead from `scalars`. `grid` says whether the grid is on.
pub fn paint_figure(
    state: &LinesState,
    painter: &egui::Painter,
    clip: Rect,
    span: [f64; 4],
    axes: &[Axis; 2],
    grid: bool,
    (ground, plane, scalars, extra): (
        &FigureGround,
        Option<&FigurePlane>,
        Option<&FigureScalars>,
        Vec<Request>,
    ),
) {
    let mut contours = state.contours.borrow_mut();
    if !state.visible {
        contours.update(painter.ctx(), &state.sets, None, (clip, span));
        return;
    }
    let on = over_picture((clip, span), ground.rect);
    contours.update(
        painter.ctx(),
        &state.sets,
        plane.filter(|_| on.is_some()),
        on.unwrap_or((clip, span)),
    );
    let painter = painter.with_clip_rect(clip.intersect(painter.clip_rect()));
    let mut requests = Vec::new();
    if grid {
        requests.extend(grid_requests(&state.library, axes, clip));
    }
    for set in &state.sets {
        let Some(style) = state.library.resolve(&set.line) else {
            continue;
        };
        for (level, points, closed) in contours.lines(set, plane, (clip, span)) {
            requests.push(Request {
                line: Polyline { points, closed },
                style: style.clone(),
                label: Some(level),
                text: None,
            });
        }
    }
    if let Some(scalars) = scalars {
        let key = serde_json::to_string(&state.sets).unwrap_or_default();
        let mut cache = state.cache.borrow_mut();
        if cache
            .as_ref()
            .is_none_or(|c| c.id != scalars.id || c.key != key)
        {
            let mut held = cache.take().map_or_else(HeldRanges::default, |c| c.held);
            let mut ranges = plane.map_or_else(
                || vec![None; state.sets.len()],
                |p| held.of_sets(&state.sets, &p.anchor),
            );
            let sets = extract_sets(&state.sets, scalars, &mut ranges);
            if let Some(p) = plane {
                held.hold(&state.sets, &p.anchor, ranges);
            }
            *cache = Some(Cached {
                id: scalars.id,
                key,
                sets,
                held,
            });
        }
        let cached = cache.as_ref().expect("the cache was just filled");
        for (set, contours) in state.sets.iter().zip(&cached.sets) {
            let Some(style) = state.library.resolve(&set.line) else {
                continue;
            };
            for c in contours {
                requests.push(Request {
                    line: Polyline {
                        points: c
                            .points
                            .iter()
                            .map(|p| to_screen(*p, scalars, clip, span))
                            .collect(),
                        closed: c.closed,
                    },
                    style: style.clone(),
                    label: Some(c.level),
                    text: None,
                });
            }
        }
    }
    requests.extend(extra);
    let reads_ground = requests
        .iter()
        .any(|r| matches!(r.style.ink, Ink::Smart { .. }));
    let under = Under {
        requests: requests.into_iter().flat_map(|r| near(r, clip)).collect(),
        clip,
        span,
        ground: reads_ground.then(|| ground.clone()),
        pixels_per_point: painter.ctx().pixels_per_point(),
    };
    let mut strokes = state.strokes.borrow_mut();
    if strokes.as_ref().is_none_or(|s| s.under != under) {
        #[cfg(test)]
        state.built.set(state.built.get() + 1);
        let drawing = build(
            &under.requests,
            &Func(|p| ground_at(ground, clip, span, p)),
            &measure_with(&painter),
        );
        *strokes = Some(Strokes {
            under,
            meshes: meshes(&drawing).into_iter().map(Arc::new).collect(),
            labels: drawing.labels,
        });
    }
    let strokes = strokes.as_ref().expect("the strokes were just built");
    paint_strokes(&painter, &strokes.meshes, &strokes.labels);
}

/// The axes' lines and labels for the figure at `figure` (points, y down) whose axes read `ranges`.
pub fn axes_drawing(state: &LinesState, figure: Rect, scales: &[Vec<Scale>; 4]) -> AxesDrawing {
    build_axes(
        &state.axes,
        scales,
        [
            f64::from(figure.min.x),
            f64::from(figure.min.y),
            f64::from(figure.max.x),
            f64::from(figure.max.y),
        ],
        &|l| state.library.resolve(l),
    )
}

/// Draws the axes round `figure`: ticks and the frame as lines, the labels in the mono face. A label may reach left to
/// `left`, the vertical ruler's room ([`crate::explore::axis_labels::left_room`]), less the titles' bands.
pub fn paint_axes(
    state: &LinesState,
    painter: &egui::Painter,
    figure: Rect,
    left: f32,
    scales: &[Vec<Scale>; 4],
) {
    if !state.visible || state.axes.ends_only {
        return;
    }
    let drawing = axes_drawing(state, figure, scales);
    let lines = build(
        &drawing.requests,
        &Func(|_| [0.0; 3]),
        &measure_with(painter),
    );
    for mesh in meshes(&lines) {
        painter.add(mesh);
    }
    let within = tick_room(figure, left);
    for t in &drawing.texts {
        let rect = tick_rect(painter, t);
        if within.contains_rect(rect) {
            paint_tick_text(painter, t, rect.center());
        }
    }
}

/// Where the tick labels may stand: the figure and its strips, less each strip's outer band
/// ([`crate::layout::AXIS_TITLE`]), which the axis's title takes. Don't let a label into the band: the title is placed
/// beyond the outermost label, and a label there would push it off the strip.
pub fn tick_room(figure: Rect, left: f32) -> Rect {
    Rect::from_min_max(
        Pos2::new(left + crate::layout::AXIS_TITLE, figure.min.y),
        figure.max + egui::vec2(0.0, crate::layout::AXIS_X_H - crate::layout::AXIS_TITLE),
    )
}

/// The rects of the tick labels [`paint_axes`] draws, those under the figure then those left of it: what the titles
/// stand beyond. Empty with the ticks off.
pub fn tick_rects(
    state: &LinesState,
    painter: &egui::Painter,
    figure: Rect,
    left: f32,
    scales: &[Vec<Scale>; 4],
) -> [Vec<Rect>; 2] {
    let mut out = [Vec::new(), Vec::new()];
    if !state.visible || state.axes.ends_only {
        return out;
    }
    let within = tick_room(figure, left);
    for t in &axes_drawing(state, figure, scales).texts {
        let rect = tick_rect(painter, t);
        if !within.contains_rect(rect) {
            continue;
        }
        if rect.min.y >= figure.max.y {
            out[0].push(rect);
        } else if rect.max.x <= figure.min.x {
            out[1].push(rect);
        }
    }
    out
}

/// A tick label's box as drawn: its anchor point placed on its text's size.
fn tick_rect(painter: &egui::Painter, t: &TickText) -> Rect {
    let size = painter
        .layout_no_wrap(
            t.text.clone(),
            FontId::monospace(t.size as f32),
            Color32::WHITE,
        )
        .size();
    let centre = Pos2::new(
        t.at[0] as f32 + (0.5 - t.anchor[0] as f32) * size.x,
        t.at[1] as f32 + (0.5 - t.anchor[1] as f32) * size.y,
    );
    Rect::from_center_size(centre, size)
}

/// Draws one tick label centred on `centre`.
fn paint_tick_text(painter: &egui::Painter, t: &TickText, centre: Pos2) {
    let font = FontId::monospace(t.size as f32);
    let alpha = (t.opacity.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    let c = |rgb: [u8; 3]| Color32::from_rgba_unmultiplied(rgb[0], rgb[1], rgb[2], alpha);
    paint_text(
        painter,
        &t.text,
        font,
        centre,
        0.0,
        (
            c(t.colour),
            t.halo.as_ref().map(|h| (c(h.colour), h.width as f32)),
        ),
    );
}

/// The major tick values the axes would label on the horizontal axis over `figure`, for the tests and the readout.
pub fn horizontal_ticks(state: &LinesState, figure: Rect, axes: &[Axis; 2]) -> Vec<f64> {
    major_values(
        &state.axes.major.which,
        axes[0].low,
        axes[0].high,
        f64::from(figure.width()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The app starts where the PoC's boards do: the energy set (list levels, Screen contour, label "E {:.3f}"), the
    /// dashed second set, the Screen axes, the grid's 0.1 step, and the lines shown.
    fn defaults_hold(state: &LinesState, step: f64) {
        use engine::render::lines::model::{Levels, ReadAt};
        assert!(state.visible);
        assert_eq!(state.preset, Preset::Screen);
        assert_eq!(state.sets.len(), 2);
        let energy = &state.sets[0];
        assert_eq!(energy.name, "Energy E");
        assert_eq!(energy.expr, "E");
        assert_eq!(energy.read_at, ReadAt::StartingState);
        assert_eq!(
            energy.levels,
            Levels::List(vec![-0.235, -0.225, -0.215, -0.205, -0.198])
        );
        assert!(!energy.log_spacing && !energy.follow_view);
        assert_eq!(energy.line.style, SCREEN_CONTOUR);
        let label = energy.line.overrides.label.as_ref().expect("label");
        assert_eq!((label.prefix.as_str(), label.precision), ("E ", 3));
        assert_eq!(state.sets[1].line.style, DASHED_SECONDARY);
        assert!(!state.axes.ends_only && state.axes.frame.is_none());
        assert_eq!(step, 0.1);
    }

    #[test]
    fn the_defaults_start_where_the_mock_ups_do() {
        defaults_hold(&LinesState::default(), GRID_STEP);
    }

    #[test]
    fn the_defaults_check_fails_on_a_changed_default() {
        let fails = |check: &(dyn Fn() + std::panic::RefUnwindSafe)| {
            std::panic::catch_unwind(check).is_err()
        };
        assert!(fails(&|| {
            let mut state = LinesState::default();
            state.sets[0].levels = Levels::List(vec![-0.3]);
            defaults_hold(&state, GRID_STEP);
        }));
        assert!(fails(&|| defaults_hold(&LinesState::default(), 0.2)));
    }

    // Pass criteria, written before the run: `--lines none` leaves no contour set and switches the free-fall plane's
    // landmarks and equator off; without the flag the landmarks and the equator are on. Control: the state with no flag
    // does not pass the `none` check.
    fn check_none(state: &LinesState) {
        assert!(state.sets.is_empty(), "contour sets remain");
        assert!(!state.landmarks && !state.equator, "overlays remain");
    }

    #[test]
    fn lines_none_leaves_a_bare_figure() {
        check_none(&LinesState::from_flags(Some("none"), None).expect("a known flag"));
        let default = LinesState::from_flags(None, None).expect("no flag");
        assert!(default.landmarks && default.equator);
        assert!(std::panic::catch_unwind(|| check_none(&LinesState::default())).is_err());
    }

    // Pass criteria, written before the run: `--lines [name]` draws that primitive's contours alone, for every registered
    // primitive; a name the registry does not hold is refused. Control: the check fails for another primitive's name.
    #[test]
    fn lines_takes_a_primitive_in_brackets() {
        let check = |flag: &str, name: &str| {
            let state = LinesState::from_flags(Some(flag), None).expect("a known flag");
            assert_eq!(state.sets.len(), 1);
            assert!(state.draws_primitive(name), "{flag} does not draw {name}");
        };
        for name in engine::contours::primitives() {
            check(&format!("[{name}]"), name);
        }
        assert!(LinesState::from_flags(Some("[nothing]"), None).is_err());
        assert!(std::panic::catch_unwind(|| check("[Q]", "tidal ratio")).is_err());
    }

    const CLIP: Rect = Rect {
        min: Pos2::new(10.0, 20.0),
        max: Pos2::new(210.0, 140.0),
    };

    /// What one frame's figure is drawn from.
    #[derive(Clone)]
    struct Scene {
        line: Request,
        span: [f64; 4],
        ground: FigureGround,
    }

    type Change = fn(&mut Scene);

    fn scene(ink: Ink) -> Scene {
        let mut style = Library::default()
            .resolve(&LineRef::named(SCREEN_CONTOUR))
            .expect("the style");
        style.ink = ink;
        Scene {
            line: Request {
                line: Polyline::open(vec![[20.0, 30.0], [120.0, 90.0], [200.0, 60.0]]),
                style,
                label: Some(-0.2),
                text: None,
            },
            span: [0.0, 0.0, 1.0, 1.0],
            ground: FigureGround {
                rect: [0.0, 0.0, 1.0, 1.0],
                size: [1, 1],
                rgba: vec![0, 0, 0, 255],
                background: [0; 3],
            },
        }
    }

    /// One frame of `scene` on `state`: what it paints.
    fn painted(ctx: &egui::Context, state: &LinesState, scene: &Scene) -> Vec<egui::Shape> {
        let axes = [0, 1].map(|_| Axis {
            name: String::new(),
            low: 0.0,
            high: 1.0,
        });
        let mut out = ctx.run_ui(Default::default(), |ui| {
            paint_figure(
                state,
                ui.painter(),
                CLIP,
                scene.span,
                &axes,
                false,
                (&scene.ground, None, None, vec![scene.line.clone()]),
            );
        });
        out.textures_delta.clear();
        out.shapes.into_iter().map(|s| s.shape).collect()
    }

    /// Pass criterion: ten frames of a still figure build its strokes once. After a change of the line, its style, the
    /// span or, under smart ink, the colours beneath, a frame builds them once more and paints what a state that never
    /// drew the old ones paints; under fixed ink a change of the colours builds nothing.
    /// Controls: the strokes dropped each frame; the old strokes taken for the new figure's.
    fn check_strokes(dropped: bool, stale: bool) {
        let smart = Ink::Smart {
            radius: 6.0,
            hysteresis: 0.25,
            mode: engine::render::lines::model::SmartMode::LightDark,
        };
        let changes: [(&str, Change); 4] = [
            ("line", |s| s.line.line.points[1][1] = 100.0),
            ("style", |s| s.line.style.stroke.width += 1.0),
            ("span", |s| s.span = [0.0, 0.0, 0.5, 0.5]),
            ("colours", |s| s.ground.rgba = vec![255; 4]),
        ];
        for (name, change) in changes {
            for ink in [Ink::Fixed, smart] {
                let ctx = egui::Context::default();
                let state = LinesState::default();
                let mut scene = scene(ink);
                for _ in 0..10 {
                    if dropped {
                        *state.strokes.borrow_mut() = None;
                    }
                    painted(&ctx, &state, &scene);
                }
                assert_eq!(state.built.get(), 1, "a still figure's strokes built again");
                change(&mut scene);
                let fresh = LinesState::default();
                let want = painted(&ctx, &fresh, &scene);
                if stale {
                    let under = fresh.strokes.take().expect("strokes").under;
                    state.strokes.borrow_mut().as_mut().expect("strokes").under = under;
                }
                assert!(
                    painted(&ctx, &state, &scene) == want,
                    "the strokes of the old {name}"
                );
                let again = usize::from(name != "colours" || ink != Ink::Fixed);
                assert_eq!(state.built.get(), 1 + again, "after a change of the {name}");
            }
        }
    }

    #[test]
    fn a_still_figure_keeps_its_strokes() {
        use crate::tests::support::rejects;
        check_strokes(false, false);
        rejects("the strokes dropped", || check_strokes(true, false));
        rejects("the old strokes kept", || check_strokes(false, true));
    }

    /// Pass criterion: a line that runs a thousand figure widths either way is drawn over the figure with at most ten
    /// labels, and one 10⁸ px long the same. Control: the line whole, which has a label every few hundred px.
    fn check_far_line(reaches: &[f64], labels: &dyn Fn(&Scene) -> usize) {
        for &reach in reaches {
            let mut scene = scene(Ink::Fixed);
            scene.line.line = Polyline::open(vec![[-reach, 80.0], [reach, 80.0]]);
            let n = labels(&scene);
            assert!((1..=10).contains(&n), "{n} labels at {reach} px");
        }
    }

    #[test]
    fn a_line_far_past_the_figure_is_built_near_it_only() {
        use crate::tests::support::rejects_with;
        let ctx = egui::Context::default();
        check_far_line(&[2e5, 1e8], &|scene| {
            let state = LinesState::default();
            painted(&ctx, &state, scene);
            let strokes = state.strokes.borrow();
            strokes.as_ref().expect("strokes").labels.len()
        });
        rejects_with("the line whole", "labels at", || {
            check_far_line(&[2e5], &|scene| {
                build(
                    std::slice::from_ref(&scene.line),
                    &Func(|_| [0.0; 3]),
                    &|text, size| [text.len() as f64 * size, size],
                )
                .labels
                .len()
            });
        });
    }
}
