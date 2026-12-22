//! Points of interest on the figure: saved signed states, a star on the chart
//! where each one is, and "similar systems" contours through it. Display only: the store is the app's, beside the line
//! settings, and nothing here reaches the sim key, a payload or a statistic. The marks are `engine::points_of_interest`'s,
//! `place`'s answer for the latent chart; the stars and contours are line-engine requests, drawn in the one overlay pass
//! with the other lines.
//!
//! A filled star is the chart passing through the point within the lock's tolerance; a hollow one is the nearest chart
//! point, and both carry the off-slice distance. A similar-systems contour is the set where a registry property equals
//! the point's value at its `I = 1` representative, found by marching squares over the property's own forward formula
//! at the samples of the view: no inverse.

use std::cell::RefCell;

use eframe::egui::Rect;
use engine::chart_authoring::registry::Registry;
use engine::contract::sim_config::Plane;
use engine::points_of_interest::{self as poi, Mark, PointError, PointStore};
use engine::render::lines::contour::{extract, Grid};
use engine::render::lines::draw::Request;
use engine::render::lines::model::{
    Cap, Join, LabelStyle, Library, LineRef, Position, Stroke, DASHED_SECONDARY, SCREEN_CONTOUR,
};
use engine::render::lines::polyline::{Polyline, Pt};

use crate::explore::lines::{to_screen, Contour};
use crate::side::FigureScalars;

/// The star's outer radius, base px.
pub const STAR_RADIUS_PX: f64 = 9.0;
/// The half-width of a marker's diamond, points.
const MARKER_RADIUS_PX: f64 = 5.0;
/// Half the length of the line a star's label rides, base px.
const LABEL_REACH_PX: f64 = 100.0;
/// Room a marker's name needs either side of its centre, base px: a label nearer a clip's side edge is moved in.
const LABEL_HALF_WIDTH_PX: f64 = 30.0;
/// How far above the star's top the label's line runs, base px.
const LABEL_LIFT_PX: f64 = 8.0;
/// The inner radius over the outer one.
const INNER_RATIO: f64 = 0.45;
/// The radii a filled star's nested outlines are drawn at, over the outer radius: a hollow star has the first alone.
pub const FILL_RINGS: [f64; 4] = [1.0, 0.75, 0.5, 0.25];
/// The stars' and contours' ink.
const INK: [u8; 3] = [0xF2, 0xC1, 0x4E];
/// The most points kept: each has a removal the keyboard reaches by its place in the list.
pub const MAX_POINTS: usize = 8;
/// The samples across and up a similar-systems contour is found over.
pub const CONTOUR_SAMPLES: usize = 64;

/// What Overlays ▾ asked of the points.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    /// Show or hide every star and contour of the points.
    Show,
    /// Save the pixel last under the cursor as this name.
    Save(String),
    /// The name being typed changed.
    Draft(String),
    /// Save the pixel last under the cursor as the name being typed.
    SaveDraft,
    /// Remove the point of this name.
    Remove(String),
    /// Remove the point in this place of the list.
    RemoveAt(usize),
    /// Show or hide the contours of this registry property through every point.
    Similar(String),
}

/// The points as the app holds them.
#[derive(Debug)]
pub struct PointsState {
    pub store: PointStore,
    pub show: bool,
    /// The registry properties whose contours through each point are drawn.
    pub similar: Vec<String>,
    /// The name being typed for the next save.
    pub draft: String,
    /// Why the last input was refused.
    pub note: Option<String>,
    /// The figure point last under the cursor: the pixel a save takes.
    pub last_hover: Option<[f64; 2]>,
    /// Counts the changes to the store, so a cache can tell it moved without comparing every state.
    rev: u64,
    cache: RefCell<Option<Cached>>,
    marks: RefCell<Option<Marks>>,
}

/// The stars as last placed, for the store revision and plane they were placed for.
#[derive(Debug)]
struct Marks {
    rev: u64,
    plane: Plane,
    stars: Vec<Star>,
}

/// The contours of every point's every property, as last found.
#[derive(Debug)]
struct Cached {
    rev: u64,
    plane: Plane,
    span: [f64; 4],
    similar: Vec<String>,
    /// `(property, level, contours)` per point and property, in sample units of the view.
    sets: Vec<(String, f64, Vec<Contour>)>,
}

impl Default for PointsState {
    fn default() -> Self {
        Self {
            store: PointStore::default(),
            show: true,
            similar: Vec::new(),
            draft: String::new(),
            note: None,
            last_hover: None,
            rev: 0,
            cache: RefCell::new(None),
            marks: RefCell::new(None),
        }
    }
}

impl PointsState {
    /// Applies what the menu asked for on the chart of `plane`.
    pub fn apply(&mut self, act: &Act, plane: &Plane) {
        match act {
            Act::Show => self.show = !self.show,
            Act::Save(name) => {
                self.note = None;
                let name = name.trim();
                match self.last_hover {
                    None => self.note = Some("no pixel was under the cursor".to_owned()),
                    Some(_) if self.store.points().len() >= MAX_POINTS => {
                        self.note = Some("the list is full".to_owned())
                    }
                    Some(at) => match self.store.save_pixel(name, plane, at) {
                        Ok(()) => self.rev += 1,
                        Err(PointError::EmptyName) => {
                            self.note = Some("a name is needed".to_owned())
                        }
                        Err(PointError::Duplicate(_)) => {
                            self.note = Some("that name is taken".to_owned())
                        }
                        Err(PointError::NotFinite) => {
                            self.note = Some("that pixel has no state".to_owned())
                        }
                    },
                }
            }
            Act::Draft(text) => self.draft.clone_from(text),
            Act::SaveDraft => {
                self.apply(&Act::Save(self.draft.clone()), plane);
                if self.note.is_none() {
                    self.draft.clear();
                }
            }
            Act::Remove(name) => {
                self.store.remove(name);
                self.rev += 1;
            }
            Act::RemoveAt(i) => {
                if let Some(name) = self.store.points().get(*i).map(|p| p.name.clone()) {
                    self.apply(&Act::Remove(name), plane);
                }
            }
            Act::Similar(name) => {
                if let Some(i) = self.similar.iter().position(|s| s == name) {
                    self.similar.remove(i);
                } else {
                    self.similar.push(name.clone());
                }
            }
        }
    }
}

/// One point's mark on the chart: its name and where `place` puts it.
#[derive(Clone, Debug, PartialEq)]
pub struct Star {
    pub name: String,
    pub mark: Mark<1>,
}

impl PointsState {
    /// The mark of every saved point on the latent chart of `plane`: the encode solve runs again only when the store or
    /// the plane changed.
    pub fn stars(&self, plane: &Plane) -> Vec<Star> {
        let mut marks = self.marks.borrow_mut();
        if marks
            .as_ref()
            .is_none_or(|m| m.rev != self.rev || &m.plane != plane)
        {
            *marks = Some(Marks {
                rev: self.rev,
                plane: plane.clone(),
                stars: stars(&self.store, plane),
            });
        }
        marks.as_ref().expect("filled above").stars.clone()
    }
}

/// The mark of every saved point on the latent chart of `plane`.
pub fn stars(store: &PointStore, plane: &Plane) -> Vec<Star> {
    store
        .points()
        .iter()
        .map(|p| Star {
            name: p.name.clone(),
            mark: poi::mark_on_plane(plane, p),
        })
        .collect()
}

/// The outline of a star of outer radius `radius` about `centre` (screen, y down), one point up.
pub fn star_outline(centre: Pt, radius: f64) -> Vec<Pt> {
    (0..10)
        .map(|k| {
            let r = if k % 2 == 0 {
                radius
            } else {
                radius * INNER_RATIO
            };
            let a = f64::from(k) * core::f64::consts::PI / 5.0;
            [centre[0] + r * libm::sin(a), centre[1] - r * libm::cos(a)]
        })
        .collect()
}

/// A line of the points' ink, its labels reading `prefix` and then the value.
fn style(
    library: &Library,
    base: &str,
    prefix: String,
) -> Option<engine::render::lines::model::LineStyle> {
    let mut line = LineRef::named(base);
    line.overrides.stroke = Some(Stroke {
        colour: INK,
        width: 1.5,
        opacity: 1.0,
        cap: Cap::Round,
        join: Join::Round,
    });
    let mut label: LabelStyle = library.styles.get(base)?.label.clone();
    label.prefix = prefix;
    label.position = Position::Above;
    label.offset_px = STAR_RADIUS_PX + 4.0;
    label.precision = 3;
    label.trim_zeros = true;
    line.overrides.label = Some(label);
    library.resolve(&line)
}

/// The requests of the stars over the figure `clip` showing `span`: each a closed outline, a filled star's with its
/// nested rings, labelled with the off-slice distance; a point the chart leaves draws none.
pub fn star_requests(
    library: &Library,
    stars: &[Star],
    clip: Rect,
    span: [f64; 4],
) -> Vec<Request> {
    let mut out = Vec::new();
    for star in stars {
        let (at, off_slice, filled) = match star.mark {
            Mark::Filled { at, off_slice, .. } => (at, off_slice, true),
            Mark::Hollow { at, off_slice, .. } => (at, off_slice, false),
            Mark::Absent(_) => continue,
        };
        let fx = (at[0] - span[0]) / (span[2] - span[0]);
        let fy = (at[1] - span[1]) / (span[3] - span[1]);
        let centre = [
            f64::from(clip.min.x) + fx * f64::from(clip.width()),
            f64::from(clip.max.y) - fy * f64::from(clip.height()),
        ];
        let reach = STAR_RADIUS_PX;
        if centre[0] < f64::from(clip.min.x) - reach
            || centre[0] > f64::from(clip.max.x) + reach
            || centre[1] < f64::from(clip.min.y) - reach
            || centre[1] > f64::from(clip.max.y) + reach
        {
            continue;
        }
        let Some(style) = style(library, SCREEN_CONTOUR, format!("{}  Δ ", star.name)) else {
            continue;
        };
        let rings = if filled {
            &FILL_RINGS[..]
        } else {
            &FILL_RINGS[..1]
        };
        for ring in rings {
            out.push(Request {
                line: Polyline {
                    points: star_outline(centre, STAR_RADIUS_PX * ring),
                    closed: true,
                },
                style: style.clone(),
                label: None,
                text: None,
            });
        }
        out.push(label_over(&style, centre, Some(off_slice), None));
    }
    out
}

/// A label riding an unseen line above `centre`, reading `value` or, where given, `text` in its place: a label placed
/// along a small outline would turn with it and collide with it. The line is as long as its one label's spacing, so
/// there is exactly one.
pub(crate) fn label_over(
    style: &engine::render::lines::model::LineStyle,
    centre: Pt,
    value: Option<f64>,
    text: Option<String>,
) -> Request {
    let mut carrier = style.clone();
    carrier.stroke.opacity = 0.0;
    carrier.outline = None;
    carrier.label.spacing = 2.0 * LABEL_REACH_PX;
    carrier.label.position = Position::OnLine;
    carrier.label.offset_px = 0.0;
    let y = centre[1] - STAR_RADIUS_PX - LABEL_LIFT_PX;
    Request {
        line: Polyline::open(vec![
            [centre[0] - LABEL_REACH_PX, y],
            [centre[0] + LABEL_REACH_PX + 1.0, y],
        ]),
        style: carrier,
        label: value.or(Some(0.0)),
        text,
    }
}

/// The style of a label drawn by [`label_over`]: the points' ink, its text what the request gives.
pub(crate) fn label_style(library: &Library) -> Option<engine::render::lines::model::LineStyle> {
    style(library, SCREEN_CONTOUR, String::new())
}

/// A marker: a small diamond about `centre` (screen, y down) with `name` above it, in the points' ink, through the line
/// system like a star. Nothing for a centre outside `clip`.
pub fn marker_requests(library: &Library, centre: Pt, name: &str, clip: Rect) -> Vec<Request> {
    let reach = MARKER_RADIUS_PX;
    if centre[0] < f64::from(clip.min.x) - reach
        || centre[0] > f64::from(clip.max.x) + reach
        || centre[1] < f64::from(clip.min.y) - reach
        || centre[1] > f64::from(clip.max.y) + reach
    {
        return Vec::new();
    }
    let Some(style) = style(library, SCREEN_CONTOUR, String::new()) else {
        return Vec::new();
    };
    // The label is moved in from the clip's side edges so a marker on an edge keeps its whole name; the marker stays put.
    let (lo, hi) = (
        f64::from(clip.min.x) + LABEL_HALF_WIDTH_PX,
        f64::from(clip.max.x) - LABEL_HALF_WIDTH_PX,
    );
    let label_centre = if lo <= hi {
        [centre[0].clamp(lo, hi), centre[1]]
    } else {
        centre
    };
    let diamond = vec![
        [centre[0], centre[1] - reach],
        [centre[0] + reach, centre[1]],
        [centre[0], centre[1] + reach],
        [centre[0] - reach, centre[1]],
    ];
    vec![
        Request {
            line: Polyline {
                points: diamond,
                closed: true,
            },
            style: style.clone(),
            label: None,
            text: None,
        },
        label_over(&style, label_centre, None, Some(name.to_owned())),
    ]
}

/// The requests of the similar-systems contours of every point, one set per property: the line where the property
/// equals the point's value over the view's samples.
pub fn similar_requests(
    state: &PointsState,
    library: &Library,
    plane: &Plane,
    clip: Rect,
    span: [f64; 4],
) -> Vec<Request> {
    if state.similar.is_empty() || state.store.points().is_empty() {
        return Vec::new();
    }
    let mut cache = state.cache.borrow_mut();
    if cache.as_ref().is_none_or(|c| {
        c.rev != state.rev || c.span != span || c.similar != state.similar || &c.plane != plane
    }) {
        *cache = Some(Cached {
            rev: state.rev,
            plane: plane.clone(),
            span,
            similar: state.similar.clone(),
            sets: find_contours(state, plane, span),
        });
    }
    let scalars = FigureScalars {
        id: 0,
        rect: span,
        size: [CONTOUR_SAMPLES; 2],
        names: Vec::new(),
        columns: Default::default(),
    };
    let mut out = Vec::new();
    for (property, level, contours) in &cache.as_ref().expect("filled above").sets {
        let Some(style) = style(library, DASHED_SECONDARY, format!("{property} ")) else {
            continue;
        };
        for c in contours {
            out.push(Request {
                line: Polyline {
                    points: c
                        .points
                        .iter()
                        .map(|p| to_screen(*p, &scalars, clip, span))
                        .collect(),
                    closed: c.closed,
                },
                style: style.clone(),
                label: Some(*level),
                text: None,
            });
        }
    }
    out
}

/// Every picked property's contour through every point, over `span`, in sample units.
fn find_contours(
    state: &PointsState,
    plane: &Plane,
    span: [f64; 4],
) -> Vec<(String, f64, Vec<Contour>)> {
    let registry = Registry::standard();
    let mut out = Vec::new();
    for property in &state.similar {
        let Some(values) =
            poi::property_grid(&registry, property, plane, span, [CONTOUR_SAMPLES; 2])
        else {
            continue;
        };
        let Ok(rows) = poi::properties(&registry, &[property.as_str()]) else {
            continue;
        };
        let grid = Grid {
            size: [CONTOUR_SAMPLES; 2],
            values: values
                .into_iter()
                .map(|v| v.is_finite().then_some(v))
                .collect(),
        };
        for point in state.store.points() {
            let Some(level) = poi::value_at(rows[0], &point.state) else {
                continue;
            };
            let contours = extract(&grid, level)
                .into_iter()
                .map(|(points, closed)| Contour {
                    level,
                    points,
                    closed,
                })
                .collect();
            out.push((property.clone(), level, contours));
        }
    }
    out
}

/// The registry properties a similar-systems contour may pick.
pub fn properties() -> Vec<&'static str> {
    poi::similar_rows(&Registry::standard())
}
